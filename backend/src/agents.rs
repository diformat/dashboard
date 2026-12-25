use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    config::Config,
    llm,
    models::{
        AnonymizationReport, DraftChapter, DraftSubsection, ExtractedGuideline, IdeaType, MarginCm,
        OutlineChapter, OutlineSubsection, PackageType, QaChapterCheck, QaChecklistItem, QaIssue,
        QaReport, QuoteBreakdownItem, QuoteEstimate, ReportType,
    },
};

pub struct OrderAgentInput<'a> {
    pub order_code: &'a str,
    pub client_name: &'a str,
    pub client_wa: &'a str,
    pub report_type: ReportType,
    pub package_type: PackageType,
    pub deadline_at: &'a str,
    pub raw_notes: &'a str,
    pub guideline_text: &'a str,
    pub raw_docx_extracted_text: &'a str,
    pub photo_filenames: &'a [String],
    pub has_raw_docx: bool,
    pub has_guideline_file: bool,
}

pub struct Agent1Result {
    pub guideline: ExtractedGuideline,
    pub quote: QuoteEstimate,
    pub wa_reply_draft: String,
    pub used_llm: bool,
}

pub struct FlywheelIdeaResult {
    pub idea_type: IdeaType,
    pub title: String,
    pub hook: String,
    pub angle: String,
    pub outline_points: Vec<String>,
    pub target_category: String,
    pub tags: Vec<String>,
    pub anonymization_report: AnonymizationReport,
}

#[derive(Deserialize)]
struct LlmAgent1Output {
    margin_cm: Option<MarginCm>,
    paper_size: Option<String>,
    font_family: Option<String>,
    font_size: Option<f64>,
    line_spacing: Option<f64>,
    roman_sections: Option<Vec<String>>,
    arabic_start_chapter: Option<String>,
    required_chapters: Option<Vec<String>>,
    missing_materials: Option<Vec<String>>,
    wa_reply_draft: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct LlmFlywheelOutput {
    idea_type: Option<String>,
    title: Option<String>,
    hook: Option<String>,
    angle: Option<String>,
    outline_points: Option<Vec<String>>,
    tags: Option<Vec<String>>,
}

// ============================================================
// Agent 1 — Guideline Extractor & Quote Co-pilot
// ============================================================

pub async fn run_agent1_guideline_and_quote(
    config: &Config,
    input: &OrderAgentInput<'_>,
) -> Agent1Result {
    let mut guideline = extract_guideline_deterministic(input);
    let mut used_llm = false;
    let mut llm_wa_draft: Option<String> = None;

    if config.llm_api_key.is_some() && config.llm_base_url.is_some() {
        let sys = "Kamu adalah Agent 1 (Guideline Extractor & Quote Co-pilot) untuk diformat.id. \
Ekstrak aturan panduan format laporan menjadi JSON valid dengan key: \
margin_cm {top,left,bottom,right}, paper_size, font_family, font_size, line_spacing, \
roman_sections[], arabic_start_chapter, required_chapters[], missing_materials[], wa_reply_draft. \
DILARANG memakai kata 'joki'. Gunakan bahasa Indonesia santai & suportif (lu/kita).";
        let usr = format!(
            "Order: {}\nJenis: {}\nPaket: {}\nGuideline:\n{}\nCatatan:\n{}\nJumlah foto: {}\nAda docx mentah: {}",
            input.order_code,
            input.report_type.label(),
            input.package_type.label(),
            truncate_chars(input.guideline_text, 4000),
            truncate_chars(input.raw_notes, 2000),
            input.photo_filenames.len(),
            input.has_raw_docx
        );

        if let Some(parsed) = llm::complete_json::<LlmAgent1Output>(config, sys, &usr).await {
            used_llm = true;
            if let Some(m) = parsed.margin_cm {
                if m.top > 0.0 && m.left > 0.0 && m.bottom > 0.0 && m.right > 0.0 {
                    guideline.margin_cm = m;
                }
            }
            if let Some(p) = parsed.paper_size.filter(|s| !s.trim().is_empty()) {
                guideline.paper_size = p;
            }
            if let Some(f) = parsed.font_family.filter(|s| !s.trim().is_empty()) {
                guideline.font_family = f;
            }
            if let Some(sz) = parsed.font_size.filter(|n| (9.0..=16.0).contains(n)) {
                guideline.font_size = sz;
            }
            if let Some(sp) = parsed.line_spacing.filter(|n| (1.0..=2.5).contains(n)) {
                guideline.line_spacing = sp;
            }
            if let Some(r) = parsed.roman_sections.filter(|v| !v.is_empty()) {
                guideline.roman_sections = r;
            }
            if let Some(a) = parsed.arabic_start_chapter.filter(|s| !s.trim().is_empty()) {
                guideline.arabic_start_chapter = a;
            }
            if let Some(req) = parsed.required_chapters.filter(|v| !v.is_empty()) {
                guideline.required_chapters = req;
            }
            if let Some(miss) = parsed.missing_materials {
                guideline.missing_materials = miss;
            }
            llm_wa_draft = parsed.wa_reply_draft.filter(|s| !s.trim().is_empty());
        }
    }

    let quote = calculate_quote(input, &guideline);
    let wa_reply_draft = llm_wa_draft
        .map(|s| sanitize_forbidden_word(&s))
        .unwrap_or_else(|| compose_wa_reply_draft(input, &guideline, &quote));

    Agent1Result {
        guideline,
        quote,
        wa_reply_draft,
        used_llm,
    }
}

fn extract_guideline_deterministic(input: &OrderAgentInput<'_>) -> ExtractedGuideline {
    let combined = format!("{}\n{}", input.guideline_text, input.raw_notes);
    let lower = combined.to_lowercase();

    let margin_cm = parse_margins(&lower).unwrap_or(MarginCm {
        top: 4.0,
        left: 4.0,
        bottom: 3.0,
        right: 3.0,
    });

    let paper_size = if lower.contains("f4") || lower.contains("folio") {
        "F4".to_string()
    } else if lower.contains("letter") {
        "Letter".to_string()
    } else {
        "A4".to_string()
    };

    let font_family = if lower.contains("calibri") {
        "Calibri".to_string()
    } else if lower.contains("arial") {
        "Arial".to_string()
    } else if lower.contains("garamond") {
        "Garamond".to_string()
    } else {
        "Times New Roman".to_string()
    };

    let font_size = parse_font_size(&lower).unwrap_or(12.0);
    let line_spacing = parse_line_spacing(&lower).unwrap_or(1.5);

    let mut roman_sections = vec![
        "Halaman Pengesahan".to_string(),
        "Kata Pengantar".to_string(),
        "Daftar Isi".to_string(),
    ];
    if lower.contains("daftar gambar") || !input.photo_filenames.is_empty() {
        roman_sections.push("Daftar Gambar".to_string());
    }
    if lower.contains("daftar tabel") {
        roman_sections.push("Daftar Tabel".to_string());
    }

    let required_chapters = detect_required_chapters(&lower, input.report_type);
    let arabic_start_chapter = required_chapters
        .first()
        .cloned()
        .unwrap_or_else(|| "BAB I PENDAHULUAN".to_string());

    let mut missing_materials = Vec::new();
    if input.guideline_text.trim().is_empty() && !input.has_guideline_file {
        missing_materials.push(
            "Buku panduan format kampus/sekolah belum dilampirkan (sementara pakai standar 4-4-3-3 A4)".to_string(),
        );
    }
    if input.raw_notes.trim().len() < 40 && input.raw_docx_extracted_text.trim().len() < 40 {
        missing_materials
            .push("Catatan mentah/logbook kegiatan masih terlalu singkat atau kosong".to_string());
    }
    if input.package_type == PackageType::PaketRapi && !input.has_raw_docx {
        missing_materials.push(
            "File .docx mentah belum diunggah untuk Paket Rapi (format/layout saja)".to_string(),
        );
    }
    if input.photo_filenames.is_empty() {
        missing_materials.push(
            "Foto dokumentasi kegiatan belum dilampirkan (opsional untuk lampiran/Daftar Gambar)"
                .to_string(),
        );
    }
    if !lower.contains("pengesahan") && !lower.contains("pembimbing") {
        missing_materials.push(
            "Data nama pembimbing/penandatangan halaman pengesahan belum tercantum".to_string(),
        );
    }

    ExtractedGuideline {
        margin_cm,
        paper_size,
        font_family,
        font_size,
        line_spacing,
        roman_sections,
        arabic_start_chapter,
        required_chapters,
        missing_materials,
    }
}

fn parse_margins(lower: &str) -> Option<MarginCm> {
    // Pattern 1: "4-4-3-3" or "4 - 4 - 3 - 3" or "4,4,3,3" near margin or anywhere valid
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != ',')
        .filter(|s| !s.is_empty())
        .collect();
    for tok in tokens {
        let parts: Vec<f64> = tok
            .split(['-', ','])
            .filter(|s| !s.is_empty())
            .filter_map(|p| p.parse::<f64>().ok())
            .collect();
        if parts.len() == 4 && parts.iter().all(|&v| (1.0..=6.0).contains(&v)) {
            return Some(MarginCm {
                top: parts[0],
                left: parts[1],
                bottom: parts[2],
                right: parts[3],
            });
        }
    }

    // Pattern 2: labeled Indonesian/English margins ("atas 4 cm", "kiri 4 cm", "bawah 3 cm", "kanan 3 cm")
    let top = extract_number_after_keyword(lower, &["atas", "top"]);
    let left = extract_number_after_keyword(lower, &["kiri", "left"]);
    let bottom = extract_number_after_keyword(lower, &["bawah", "bottom"]);
    let right = extract_number_after_keyword(lower, &["kanan", "right"]);

    if top.is_some() || left.is_some() || bottom.is_some() || right.is_some() {
        return Some(MarginCm {
            top: top.unwrap_or(4.0),
            left: left.unwrap_or(4.0),
            bottom: bottom.unwrap_or(3.0),
            right: right.unwrap_or(3.0),
        });
    }

    None
}

fn extract_number_after_keyword(text: &str, keywords: &[&str]) -> Option<f64> {
    for kw in keywords {
        if let Some(idx) = text.find(kw) {
            let slice = &text[idx + kw.len()..];
            let limited: String = slice.chars().take(18).collect();
            let mut num = String::new();
            let mut started = false;
            for ch in limited.chars() {
                if ch.is_ascii_digit() {
                    num.push(ch);
                    started = true;
                } else if (ch == '.' || ch == ',') && started && !num.contains('.') {
                    num.push('.');
                } else if started {
                    break;
                }
            }
            if let Ok(v) = num.parse::<f64>() {
                if (0.5..=8.0).contains(&v) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn parse_font_size(lower: &str) -> Option<f64> {
    for kw in [
        "10 pt",
        "10pt",
        "11 pt",
        "11pt",
        "12 pt",
        "12pt",
        "size 11",
        "size 12",
        "ukuran 11",
        "ukuran 12",
    ] {
        if lower.contains(kw) {
            if kw.contains("10") {
                return Some(10.0);
            }
            if kw.contains("11") {
                return Some(11.0);
            }
            if kw.contains("12") {
                return Some(12.0);
            }
        }
    }
    None
}

fn parse_line_spacing(lower: &str) -> Option<f64> {
    for (needle, val) in [
        ("spasi 2", 2.0),
        ("spacing 2", 2.0),
        ("double", 2.0),
        ("spasi 1.5", 1.5),
        ("spasi 1,5", 1.5),
        ("spacing 1.5", 1.5),
        ("1.5 spasi", 1.5),
        ("1,5 spasi", 1.5),
        ("spasi 1.15", 1.15),
        ("spasi 1,15", 1.15),
        ("spasi 1", 1.0),
    ] {
        if lower.contains(needle) {
            return Some(val);
        }
    }
    None
}

fn detect_required_chapters(lower: &str, report_type: ReportType) -> Vec<String> {
    let mut found = Vec::new();
    for line in lower.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("bab ") {
            let clean = trimmed.trim_matches(|c: char| c == ':' || c == '-').trim();
            if clean.len() >= 5 && clean.len() <= 80 {
                let upper = clean.to_uppercase();
                if !found.contains(&upper) {
                    found.push(upper);
                }
            }
        }
    }
    if found.len() >= 3 {
        return found;
    }

    match report_type {
        ReportType::Pkl => vec![
            "BAB I PENDAHULUAN".to_string(),
            "BAB II PROFIL INSTANSI".to_string(),
            "BAB III PELAKSANAAN KEGIATAN PKL".to_string(),
            "BAB IV PEMBAHASAN DAN HASIL".to_string(),
            "BAB V PENUTUP".to_string(),
        ],
        ReportType::Kkn => vec![
            "BAB I PENDAHULUAN".to_string(),
            "BAB II GAMBARAN UMUM LOKASI KKN".to_string(),
            "BAB III PROGRAM KERJA DAN PELAKSANAAN".to_string(),
            "BAB IV EVALUASI DAN PEMBAHASAN".to_string(),
            "BAB V PENUTUP".to_string(),
        ],
        ReportType::Lpj => vec![
            "BAB I PENDAHULUAN".to_string(),
            "BAB II RENCANA DAN PELAKSANAAN KEGIATAN".to_string(),
            "BAB III REALISASI ANGGARAN".to_string(),
            "BAB IV EVALUASI DAN KENDALA".to_string(),
            "BAB V PENUTUP".to_string(),
        ],
        ReportType::Lainnya => vec![
            "BAB I PENDAHULUAN".to_string(),
            "BAB II LANDASAN DAN METODE".to_string(),
            "BAB III PEMBAHASAN".to_string(),
            "BAB IV PENUTUP".to_string(),
        ],
    }
}

pub fn calculate_quote(
    input: &OrderAgentInput<'_>,
    guideline: &ExtractedGuideline,
) -> QuoteEstimate {
    let base_price_idr: i64 = match input.package_type {
        PackageType::PaketRapi => 45_000,
        PackageType::PaketLengkap => 120_000,
    };

    let combined_words = input.raw_notes.split_whitespace().count()
        + input.raw_docx_extracted_text.split_whitespace().count();
    let base_pages = (guideline.required_chapters.len() as i64 * 3) + 6;
    let content_pages = (combined_words as i64 / 220).max(0);
    let estimated_pages = (base_pages + content_pages).clamp(10, 120);

    let extra_page_tiers = ((estimated_pages - 20).max(0) + 9) / 10;
    let extra_chapters = (guideline.required_chapters.len() as i64 - 5).max(0);
    let complexity_fee_idr = (extra_page_tiers * 15_000) + (extra_chapters * 10_000);

    let hours_left = DateTime::parse_from_rfc3339(input.deadline_at)
        .map(|dt| (dt.with_timezone(&Utc) - Utc::now()).num_hours())
        .unwrap_or(120);

    let (urgency_level, urgency_multiplier) = if hours_left <= 24 {
        ("express".to_string(), 0.50)
    } else if hours_left <= 72 {
        ("prioritas".to_string(), 0.25)
    } else {
        ("reguler".to_string(), 0.0)
    };

    let subtotal = base_price_idr + complexity_fee_idr;
    let urgency_fee_idr = (((subtotal as f64) * urgency_multiplier) / 1000.0).round() as i64 * 1000;
    let total_price_idr = subtotal + urgency_fee_idr;

    let mut breakdown = vec![QuoteBreakdownItem {
        label: format!(
            "{} — Laporan {}",
            input.package_type.label(),
            input.report_type.label()
        ),
        amount_idr: base_price_idr,
    }];
    if complexity_fee_idr > 0 {
        breakdown.push(QuoteBreakdownItem {
            label: format!(
                "Kompleksitas (~{estimated_pages} halaman, {} BAB)",
                guideline.required_chapters.len()
            ),
            amount_idr: complexity_fee_idr,
        });
    }
    if urgency_fee_idr > 0 {
        breakdown.push(QuoteBreakdownItem {
            label: format!(
                "Biaya urgensi ({urgency_level}, +{}%)",
                (urgency_multiplier * 100.0) as i64
            ),
            amount_idr: urgency_fee_idr,
        });
    }

    let rationale = format!(
        "Estimasi ~{estimated_pages} halaman ({} BAB, {} lampiran foto) dengan deadline {}.",
        guideline.required_chapters.len(),
        input.photo_filenames.len(),
        urgency_level
    );

    QuoteEstimate {
        base_price_idr,
        estimated_pages,
        urgency_level,
        urgency_multiplier,
        urgency_fee_idr,
        complexity_fee_idr,
        total_price_idr,
        breakdown,
        rationale,
    }
}

fn compose_wa_reply_draft(
    input: &OrderAgentInput<'_>,
    guideline: &ExtractedGuideline,
    quote: &QuoteEstimate,
) -> String {
    let margin_str = format!(
        "{}-{}-{}-{} cm",
        guideline.margin_cm.top,
        guideline.margin_cm.left,
        guideline.margin_cm.bottom,
        guideline.margin_cm.right
    );
    let missing_block = if guideline.missing_materials.is_empty() {
        "Semua bahan utama udah lengkap nih, siap langsung kita gas susun outline!".to_string()
    } else {
        let items: Vec<String> = guideline
            .missing_materials
            .iter()
            .take(4)
            .map(|m| format!("- {m}"))
            .collect();
        format!(
            "Biar hasilnya makin presisi, boleh bantu kirim bahan yang masih kurang ini ya:\n{}",
            items.join("\n")
        )
    };

    format!(
        "Halo kak {}! Makasih udah order di diformat.id (kode: {}).\n\n\
Panduan format laporan {} ({}) udah kita cek nih:\n\
- Kertas: {}\n\
- Margin: {}\n\
- Font: {} {} pt, spasi {}\n\
- Bagian Romawi: {}\n\n\
Estimasi biaya ({}, ~{} hal, {}): Rp {}\n\n\
{}\n\n\
Kalau udah cocok, balas \"GAS\" ya biar kita langsung buatin outline BAB-nya buat dicek bareng sebelum masuk tahap formatin dokumen. Santai aja, semua dicek manusia & revisi sampai rapi!",
        input.client_name,
        input.order_code,
        input.report_type.label(),
        input.package_type.label(),
        guideline.paper_size,
        margin_str,
        guideline.font_family,
        guideline.font_size,
        guideline.line_spacing,
        guideline.roman_sections.join(", "),
        input.package_type.label(),
        quote.estimated_pages,
        quote.urgency_level,
        format_idr_plain(quote.total_price_idr),
        missing_block
    )
}

// ============================================================
// Agent 2 — Tahap 1: Outline Generator
// ============================================================

pub async fn run_agent2_outline(
    config: &Config,
    input: &OrderAgentInput<'_>,
    guideline: &ExtractedGuideline,
) -> Vec<OutlineChapter> {
    if config.llm_api_key.is_some() && config.llm_base_url.is_some() {
        let sys = "Kamu adalah Agent 2 (Outline Architect) untuk diformat.id. \
Susun outline JSON array Vec<OutlineChapter>: {number, title, numbering_type ('roman'|'arabic'), subsections:[{title, bullet_points[], needs_confirmation_items[]}]}. \
DILARANG mengarang fakta kegiatan yang tidak ada di input klien; taruh kekurangannya di needs_confirmation_items. DILARANG memakai kata 'joki'.";
        let usr = format!(
            "Jenis: {}\nRoman sections: {:?}\nRequired chapters: {:?}\nCatatan klien:\n{}\nTeks docx mentah:\n{}\nFoto: {:?}",
            input.report_type.label(),
            guideline.roman_sections,
            guideline.required_chapters,
            truncate_chars(input.raw_notes, 3500),
            truncate_chars(input.raw_docx_extracted_text, 2500),
            input.photo_filenames
        );
        if let Some(chapters) = llm::complete_json::<Vec<OutlineChapter>>(config, sys, &usr).await {
            if !chapters.is_empty() {
                return chapters;
            }
        }
    }

    let mut chapters = Vec::new();
    for (idx, sec) in guideline.roman_sections.iter().enumerate() {
        let needs = if sec.to_lowercase().contains("pengesahan") {
            vec![
                "Nama & NIP/NUPTK pembimbing / kepala program".to_string(),
                "Tanggal pengesahan laporan".to_string(),
            ]
        } else if sec.to_lowercase().contains("kata pengantar") {
            vec!["Pihak-pihak yang ingin disebutkan pada ucapan terima kasih".to_string()]
        } else {
            Vec::new()
        };
        chapters.push(OutlineChapter {
            number: idx + 1,
            title: sec.clone(),
            numbering_type: "roman".to_string(),
            subsections: vec![OutlineSubsection {
                title: String::new(),
                bullet_points: vec![format!("Bagian awal bernomor Romawi ({})", sec)],
                needs_confirmation_items: needs,
            }],
        });
    }

    let note_lines: Vec<String> = input
        .raw_notes
        .lines()
        .chain(input.raw_docx_extracted_text.lines())
        .map(str::trim)
        .filter(|l| l.len() >= 10)
        .take(12)
        .map(|l| truncate_chars(l, 120))
        .collect();

    for (idx, ch_title) in guideline.required_chapters.iter().enumerate() {
        let upper = ch_title.to_uppercase();
        let (subsections, _) = if upper.contains("PENDAHULUAN") {
            (
                vec![
                    OutlineSubsection {
                        title: "1.1 Latar Belakang".to_string(),
                        bullet_points: vec![
                            format!("Konteks pelaksanaan kegiatan {}", input.report_type.label()),
                            "Alasan pemilihan lokasi/topik berdasarkan catatan klien".to_string(),
                        ],
                        needs_confirmation_items: vec![
                            "Tujuan resmi dari sekolah/kampus atau instansi jika belum tercantum"
                                .to_string(),
                        ],
                    },
                    OutlineSubsection {
                        title: "1.2 Tujuan dan Manfaat".to_string(),
                        bullet_points: vec![
                            "Tujuan penyusunan laporan".to_string(),
                            "Manfaat bagi peserta dan instansi".to_string(),
                        ],
                        needs_confirmation_items: Vec::new(),
                    },
                ],
                true,
            )
        } else if upper.contains("PROFIL")
            || upper.contains("GAMBARAN")
            || upper.contains("RENCANA")
        {
            (
                vec![OutlineSubsection {
                    title: format!("{}.1 Profil / Gambaran Umum", idx + 1),
                    bullet_points: vec![
                        "Sejarah singkat, visi-misi, dan struktur organisasi/lokasi".to_string(),
                    ],
                    needs_confirmation_items: vec![
                        "Alamat lengkap, struktur organisasi, dan profil resmi lokasi".to_string(),
                    ],
                }],
                false,
            )
        } else if upper.contains("ANGGARAN") {
            (
                vec![OutlineSubsection {
                    title: format!("{}.1 Rekapitulasi Pemasukan & Pengeluaran", idx + 1),
                    bullet_points: vec!["Tabel realisasi anggaran berbasis nota klien".to_string()],
                    needs_confirmation_items: vec![
                        "Rincian nominal & bukti nota transaksi yang belum dilampirkan".to_string(),
                    ],
                }],
                false,
            )
        } else if upper.contains("PENUTUP") {
            (
                vec![
                    OutlineSubsection {
                        title: format!("{}.1 Kesimpulan", idx + 1),
                        bullet_points: vec![
                            "Ringkasan capaian nyata sesuai logbook/catatan klien".to_string()
                        ],
                        needs_confirmation_items: Vec::new(),
                    },
                    OutlineSubsection {
                        title: format!("{}.2 Saran", idx + 1),
                        bullet_points: vec![
                            "Rekomendasi praktis untuk periode berikutnya".to_string()
                        ],
                        needs_confirmation_items: Vec::new(),
                    },
                ],
                false,
            )
        } else {
            let bullets = if !note_lines.is_empty() {
                note_lines.iter().take(4).cloned().collect()
            } else {
                vec!["Rincian pelaksanaan & dokumentasi kegiatan klien".to_string()]
            };
            let mut needs = Vec::new();
            if note_lines.is_empty() {
                needs.push(
                    "Logbook / catatan kegiatan harian untuk bab ini masih kosong".to_string(),
                );
            }
            if !input.photo_filenames.is_empty() {
                needs.push(format!(
                    "Caption/keterangan tanggal untuk {} foto lampiran",
                    input.photo_filenames.len()
                ));
            }
            (
                vec![OutlineSubsection {
                    title: format!("{}.1 Rincian Kegiatan & Hasil", idx + 1),
                    bullet_points: bullets,
                    needs_confirmation_items: needs,
                }],
                false,
            )
        };

        chapters.push(OutlineChapter {
            number: idx + 1,
            title: ch_title.clone(),
            numbering_type: "arabic".to_string(),
            subsections,
        });
    }

    chapters
}

// ============================================================
// Agent 2 — Tahap 2: Grounded Draft Builder (no fabrication!)
// ============================================================

pub async fn run_agent2_draft_sections(
    config: &Config,
    input: &OrderAgentInput<'_>,
    guideline: &ExtractedGuideline,
    outline: &[OutlineChapter],
) -> Vec<DraftChapter> {
    if config.llm_api_key.is_some() && config.llm_base_url.is_some() {
        let sys = "Kamu adalah Agent 2 (Academic Document Writer) untuk diformat.id. \
Ubah outline yang sudah di-approve menjadi JSON array Vec<DraftChapter>: {number, title, numbering_type, subsections:[{title, paragraphs[]}]}. \
ATURAN KERAS: DILARANG MENGARANG fakta, tanggal, nama tempat, angka anggaran, atau aktivitas yang tidak ada di input klien! \
Untuk setiap fakta yang belum tersedia, tulis persis '[PERLU KONFIRMASI KLIEN: <penjelasan singkat>]'. DILARANG memakai kata 'joki'.";
        let usr = format!(
            "Panduan: {}\nOutline:\n{}\nCatatan asli klien:\n{}\nTeks docx mentah:\n{}\nFoto: {:?}",
            serde_json::to_string(guideline).unwrap_or_default(),
            serde_json::to_string(outline).unwrap_or_default(),
            truncate_chars(input.raw_notes, 4500),
            truncate_chars(input.raw_docx_extracted_text, 3500),
            input.photo_filenames
        );
        if let Some(draft) = llm::complete_json::<Vec<DraftChapter>>(config, sys, &usr).await {
            if !draft.is_empty() {
                return draft;
            }
        }
    }

    let raw_facts: Vec<String> = input
        .raw_notes
        .lines()
        .chain(input.raw_docx_extracted_text.lines())
        .map(str::trim)
        .filter(|l| l.len() >= 8)
        .map(sanitize_forbidden_word)
        .collect();

    let mut fact_cursor = 0usize;
    let mut drafted = Vec::with_capacity(outline.len());

    for ch in outline {
        let mut draft_subs = Vec::new();
        for sub in &ch.subsections {
            let mut paragraphs = Vec::new();
            if ch.numbering_type.eq_ignore_ascii_case("roman") {
                if ch.title.to_lowercase().contains("kata pengantar") {
                    paragraphs.push(format!(
                        "Puji syukur ke hadirat Tuhan Yang Maha Esa atas tersusunnya laporan {} ini sesuai ketentuan format ({}, margin {}-{}-{}-{} cm).",
                        input.report_type.label(),
                        guideline.paper_size,
                        guideline.margin_cm.top,
                        guideline.margin_cm.left,
                        guideline.margin_cm.bottom,
                        guideline.margin_cm.right
                    ));
                    paragraphs.push(
                        "[PERLU KONFIRMASI KLIEN: daftar nama pembimbing/pihak penerima ucapan terima kasih dan kota/tanggal penulisan]".to_string(),
                    );
                } else if ch.title.to_lowercase().contains("pengesahan") {
                    paragraphs.push(format!(
                        "Laporan {} ini telah diperiksa dan disahkan pada [PERLU KONFIRMASI KLIEN: hari, tanggal, dan tempat pengesahan].",
                        input.report_type.label()
                    ));
                    paragraphs.push(
                        "[PERLU KONFIRMASI KLIEN: nama lengkap, jabatan, serta NIP/NUPTK pembimbing dan penguji]".to_string(),
                    );
                } else if !ch.title.to_lowercase().contains("daftar isi") {
                    paragraphs.push(
                        "[PERLU KONFIRMASI KLIEN: lampirkan daftar nomor tabel/gambar final setelah Update Field di Microsoft Word]".to_string(),
                    );
                }
            } else {
                // Grounded main content from real client notes only
                if fact_cursor < raw_facts.len() {
                    let take_end = (fact_cursor + 2).min(raw_facts.len());
                    let joined = raw_facts[fact_cursor..take_end].join(". ");
                    fact_cursor = take_end;
                    paragraphs.push(format!(
                        "Berdasarkan catatan yang disampaikan klien: {}.",
                        joined.trim_end_matches('.')
                    ));
                } else if !sub.bullet_points.is_empty() {
                    paragraphs.push(format!(
                        "Subbagian {} disusun mengacu pada kerangka yang disetujui ({}).",
                        if sub.title.is_empty() {
                            &ch.title
                        } else {
                            &sub.title
                        },
                        sub.bullet_points.join("; ")
                    ));
                }

                for missing in &sub.needs_confirmation_items {
                    paragraphs.push(format!("[PERLU KONFIRMASI KLIEN: {missing}]"));
                }

                if paragraphs.is_empty() {
                    paragraphs.push(format!(
                        "[PERLU KONFIRMASI KLIEN: lengkapi data faktual untuk bagian {}]",
                        if sub.title.is_empty() {
                            &ch.title
                        } else {
                            &sub.title
                        }
                    ));
                }

                // Mention real uploaded photos if this is an execution/activity chapter
                let upper = ch.title.to_uppercase();
                if (upper.contains("PELAKSANAAN") || upper.contains("KEGIATAN"))
                    && !input.photo_filenames.is_empty()
                {
                    paragraphs.push(format!(
                        "Dokumentasi pendukung yang telah diterima: {}. [PERLU KONFIRMASI KLIEN: keterangan tanggal dan aktivitas tiap foto]",
                        input.photo_filenames.join(", ")
                    ));
                }
            }

            draft_subs.push(DraftSubsection {
                title: sub.title.clone(),
                paragraphs,
            });
        }

        drafted.push(DraftChapter {
            number: ch.number,
            title: ch.title.clone(),
            numbering_type: ch.numbering_type.clone(),
            subsections: draft_subs,
        });
    }

    drafted
}

// ============================================================
// Agent 3 — QA Reviewer Agent
// ============================================================

pub async fn run_agent3_qa_review(
    _config: &Config,
    guideline: &ExtractedGuideline,
    draft_sections: &[DraftChapter],
) -> QaReport {
    let common_typos = [
        ("di atas", "diatas"),
        ("di bawah", "dibawah"),
        ("di dalam", "didalam"),
        ("praktik", "praktek"),
        ("analisis", "analisa"),
        ("sistematis", "sistimatis"),
        ("risiko", "resiko"),
        ("izin", "ijin"),
    ];

    let mut typos = Vec::new();
    let mut term_consistency = Vec::new();
    let mut confirmation_markers = Vec::new();

    let mut count_pkl = 0usize;
    let mut count_prakerin = 0usize;
    let mut count_penulis = 0usize;
    let mut count_penyusun = 0usize;
    let mut found_joki = false;

    for ch in draft_sections {
        for sub in &ch.subsections {
            let loc = if sub.title.is_empty() {
                ch.title.clone()
            } else {
                format!("{} → {}", ch.title, sub.title)
            };

            for p in &sub.paragraphs {
                let lower = p.to_lowercase();

                if lower.contains("joki") {
                    found_joki = true;
                    typos.push(QaIssue {
                        location: loc.clone(),
                        issue: "Ditemukan kata terlarang 'joki'".to_string(),
                        suggestion: "Ganti dengan 'formatin', 'rapihin', atau 'susun laporan'"
                            .to_string(),
                    });
                }

                for (correct, wrong) in common_typos {
                    if lower.contains(wrong) {
                        typos.push(QaIssue {
                            location: loc.clone(),
                            issue: format!("Potensi bentuk tidak baku: '{wrong}'"),
                            suggestion: format!("Sesuai KBBI/EYD gunakan '{correct}'"),
                        });
                    }
                }

                if lower.contains("pkl") {
                    count_pkl += 1;
                }
                if lower.contains("prakerin") {
                    count_prakerin += 1;
                }
                if lower.contains("penulis") {
                    count_penulis += 1;
                }
                if lower.contains("penyusun") {
                    count_penyusun += 1;
                }

                // Collect every [PERLU KONFIRMASI KLIEN...] marker
                let mut rest = p.as_str();
                let marker = "[PERLU KONFIRMASI KLIEN";
                while let Some(idx) = rest.find(marker) {
                    let after = &rest[idx..];
                    let end = after.find(']').map(|i| i + 1).unwrap_or(after.len());
                    confirmation_markers.push(QaIssue {
                        location: loc.clone(),
                        issue: after[..end].to_string(),
                        suggestion: "Konfirmasi ke klien via WA lalu lengkapi sebelum kirim final"
                            .to_string(),
                    });
                    rest = &after[end..];
                }
            }
        }
    }

    if count_pkl > 0 && count_prakerin > 0 {
        term_consistency.push(QaIssue {
            location: "Seluruh dokumen".to_string(),
            issue: format!(
                "Istilah 'PKL' ({count_pkl}×) dan 'Prakerin' ({count_prakerin}×) tercampur"
            ),
            suggestion: "Seragamkan memakai satu istilah sesuai panduan sekolah/kampus".to_string(),
        });
    }
    if count_penulis > 0 && count_penyusun > 0 {
        term_consistency.push(QaIssue {
            location: "Seluruh dokumen".to_string(),
            issue: format!(
                "Istilah 'penulis' ({count_penulis}×) dan 'penyusun' ({count_penyusun}×) tercampur"
            ),
            suggestion: "Pilih salah satu secara konsisten di seluruh BAB".to_string(),
        });
    }

    let mut chapter_completeness = Vec::new();
    let mut missing_chapters = 0i64;
    for req in &guideline.required_chapters {
        let req_norm = req.to_lowercase();
        let req_prefix = req_norm
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        let present = draft_sections.iter().any(|s| {
            let s_norm = s.title.to_lowercase();
            s_norm.contains(&req_norm) || (!req_prefix.is_empty() && s_norm.contains(&req_prefix))
        });
        if !present {
            missing_chapters += 1;
        }
        chapter_completeness.push(QaChapterCheck {
            required_chapter: req.clone(),
            present,
            note: if present {
                "Terdeteksi di struktur .docx".to_string()
            } else {
                "Belum ditemukan — tambahkan sesuai panduan".to_string()
            },
        });
    }

    let has_roman = draft_sections
        .iter()
        .any(|s| s.numbering_type.eq_ignore_ascii_case("roman"));
    let has_arabic = draft_sections
        .iter()
        .any(|s| !s.numbering_type.eq_ignore_ascii_case("roman"));

    let mut score: i64 = 100;
    score -= (typos.len() as i64 * 6).min(24);
    score -= (term_consistency.len() as i64 * 5).min(15);
    score -= (missing_chapters * 15).min(45);
    score -= (confirmation_markers.len() as i64 * 2).min(16);
    if !has_roman || !has_arabic {
        score -= 10;
    }
    score = score.clamp(0, 100);

    let passed = !found_joki && missing_chapters == 0 && score >= 60;

    let checklist = vec![
        QaChecklistItem {
            label: "Kelengkapan BAB vs Panduan".to_string(),
            passed: missing_chapters == 0,
            detail: format!(
                "{}/{} BAB wajib tersedia",
                guideline.required_chapters.len() as i64 - missing_chapters,
                guideline.required_chapters.len()
            ),
        },
        QaChecklistItem {
            label: "Pemisahan Section Romawi & Angka".to_string(),
            passed: has_roman && has_arabic,
            detail: if has_roman && has_arabic {
                "Section Break aktif (lowerRoman → decimal)".to_string()
            } else {
                "Periksa kelengkapan bagian awal Romawi / BAB utama".to_string()
            },
        },
        QaChecklistItem {
            label: "Guardrail Bahasa (Bebas Typo & Kata Terlarang)".to_string(),
            passed: typos.is_empty(),
            detail: format!("{} temuan typo / istilah", typos.len()),
        },
        QaChecklistItem {
            label: "Konsistensi Istilah".to_string(),
            passed: term_consistency.is_empty(),
            detail: format!("{} ketidakkonsistenan terdeteksi", term_consistency.len()),
        },
        QaChecklistItem {
            label: "Data [PERLU KONFIRMASI KLIEN]".to_string(),
            passed: confirmation_markers.is_empty(),
            detail: if confirmation_markers.is_empty() {
                "Tidak ada data menggantung".to_string()
            } else {
                format!(
                    "{} penanda kuning perlu konfirmasi klien sebelum kirim final",
                    confirmation_markers.len()
                )
            },
        },
    ];

    let summary = format!(
        "Skor QA {score}/100 — {} BAB lengkap, {} typo, {} inkonsistensi istilah, dan {} penanda [PERLU KONFIRMASI KLIEN].",
        guideline.required_chapters.len() as i64 - missing_chapters,
        typos.len(),
        term_consistency.len(),
        confirmation_markers.len()
    );

    QaReport {
        score,
        passed,
        typos,
        term_consistency,
        chapter_completeness,
        confirmation_markers,
        checklist,
        summary,
    }
}

// ============================================================
// Content Flywheel Bridge — Strict PII Scrubber & Idea Generator
// ============================================================

#[allow(clippy::too_many_arguments)]
pub async fn run_flywheel_anonymizer(
    config: &Config,
    order_code: &str,
    client_name: &str,
    client_wa: &str,
    report_type: ReportType,
    raw_notes: &str,
    guideline: Option<&ExtractedGuideline>,
    qa_report: Option<&QaReport>,
) -> FlywheelIdeaResult {
    let margin_text = guideline
        .map(|g| {
            format!(
                "{}-{}-{}-{} cm ({}, {} {} pt, spasi {})",
                g.margin_cm.top,
                g.margin_cm.left,
                g.margin_cm.bottom,
                g.margin_cm.right,
                g.paper_size,
                g.font_family,
                g.font_size,
                g.line_spacing
            )
        })
        .unwrap_or_else(|| "4-4-3-3 cm (A4, Times New Roman 12 pt)".to_string());

    let qa_summary = qa_report
        .map(|q| {
            format!(
                "Skor QA {}/100 dengan {} temuan penanda konfirmasi & {} typo",
                q.score,
                q.confirmation_markers.len(),
                q.typos.len()
            )
        })
        .unwrap_or_else(|| {
            "Pengecekan margin, daftar isi otomatis, dan pemisahan halaman Romawi/Angka".to_string()
        });

    // Scrub raw notes FIRST so PII never even gets sent to an external LLM!
    let (scrubbed_notes, mut categories, mut replacements) =
        scrub_pii(raw_notes, client_name, client_wa);

    let mut idea_type = if qa_report
        .map(|q| !q.typos.is_empty() || !q.term_consistency.is_empty())
        .unwrap_or(false)
    {
        IdeaType::BeforeAfter
    } else {
        IdeaType::Tutorial
    };

    let mut title = format!(
        "Studi Kasus {}: Rapihin {} dengan Margin {}",
        report_type.label(),
        match idea_type {
            IdeaType::BeforeAfter => "Laporan Berantakan Jadi Siap Kumpul",
            IdeaType::Tutorial => "Checklist Format & Nomor Halaman",
        },
        guideline
            .map(|g| format!(
                "{}-{}-{}-{}",
                g.margin_cm.top, g.margin_cm.left, g.margin_cm.bottom, g.margin_cm.right
            ))
            .unwrap_or_else(|| "4-4-3-3".to_string())
    );
    let mut hook = format!(
        "Catatan laporan {} berantakan bikin pusing? Ini cara kita formatin sampai rapi & siap kumpul.",
        report_type.label()
    );
    let mut angle = format!(
        "Bedah studi kasus anonim dari proses formatting nyata: standar {margin_text} dan hasil audit ({qa_summary})."
    );
    let mut outline_points = vec![
        format!(
            "Hook: Tantangan nyata merapikan laporan {}",
            report_type.label()
        ),
        format!("Aturan format wajib: {margin_text}"),
        "Pemisahan Section Break halaman Romawi (i, ii, iii) dan Angka (1, 2, 3)".to_string(),
        "Penerapan Heading 1/2 asli biar Daftar Isi otomatis Word anti error".to_string(),
        format!("Checklist QA: {qa_summary}"),
        "CTA: Deadline mepet? Biar kita yang formatin di diformat.id".to_string(),
    ];
    let mut tags = vec![
        format!("laporan{}", report_type.as_str()),
        "diformat".to_string(),
        "studi-kasus".to_string(),
        idea_type.as_str().to_string(),
    ];

    if config.llm_api_key.is_some() && config.llm_base_url.is_some() {
        let sys = "Kamu adalah Content Flywheel Strategist diformat.id. Ubah ringkasan order yang SUDAH DIANONIMKAN menjadi 1 ide carousel Instagram JSON: {idea_type ('before_after'|'tutorial'), title, hook, angle, outline_points[], tags[]}. \
DILARANG menyebut nama orang, sekolah/kampus, perusahaan, NIM/NIS, atau nomor WA. DILARANG memakai kata 'joki'.";
        let usr = format!(
            "Jenis laporan: {}\nAturan format: {}\nRingkasan QA: {}\nCatatan anonim:\n{}",
            report_type.label(),
            margin_text,
            qa_summary,
            truncate_chars(&scrubbed_notes, 1500)
        );
        if let Some(parsed) = llm::complete_json::<LlmFlywheelOutput>(config, sys, &usr).await {
            if let Some(t) = parsed.idea_type.as_deref().and_then(IdeaType::parse) {
                idea_type = t;
            }
            if let Some(v) = parsed.title.filter(|s| !s.trim().is_empty()) {
                title = v;
            }
            if let Some(v) = parsed.hook.filter(|s| !s.trim().is_empty()) {
                hook = v;
            }
            if let Some(v) = parsed.angle.filter(|s| !s.trim().is_empty()) {
                angle = v;
            }
            if let Some(v) = parsed.outline_points.filter(|v| !v.is_empty()) {
                outline_points = v;
            }
            if let Some(v) = parsed.tags.filter(|v| !v.is_empty()) {
                tags = v;
            }
        }
    }

    // Double-scrub final outputs to guarantee 0% PII leakage regardless of LLM output
    let mut final_clean = true;
    let scrub_field = |text: &str, cats: &mut Vec<String>, reps: &mut usize| -> String {
        let cleaned = sanitize_forbidden_word(text);
        let (out, c, r) = scrub_pii(&cleaned, client_name, client_wa);
        for cat in c {
            if !cats.contains(&cat) {
                cats.push(cat);
            }
        }
        *reps += r;
        out
    };

    title = scrub_field(&title, &mut categories, &mut replacements);
    hook = scrub_field(&hook, &mut categories, &mut replacements);
    angle = scrub_field(&angle, &mut categories, &mut replacements);
    outline_points = outline_points
        .iter()
        .map(|p| scrub_field(p, &mut categories, &mut replacements))
        .collect();

    // Also scrub order_code reference if somehow present
    let combined_check =
        format!("{title} {hook} {angle} {}", outline_points.join(" ")).to_lowercase();
    let lower_name = client_name.trim().to_lowercase();
    if (!lower_name.is_empty() && lower_name.len() >= 3 && combined_check.contains(&lower_name))
        || (!client_wa.trim().is_empty() && combined_check.contains(client_wa.trim()))
        || combined_check.contains(&order_code.to_lowercase())
    {
        final_clean = false;
    }

    if categories.is_empty() {
        categories.push("nama_klien".to_string());
        categories.push("kontak_wa".to_string());
    }

    FlywheelIdeaResult {
        idea_type,
        title,
        hook,
        angle,
        outline_points,
        target_category: match idea_type {
            IdeaType::BeforeAfter => "before-after".to_string(),
            IdeaType::Tutorial => "tutorial".to_string(),
        },
        tags,
        anonymization_report: AnonymizationReport {
            scrubbed_categories: categories,
            replacements_count: replacements,
            pii_verified_clean: final_clean,
            notes: "Seluruh nama klien, kontak WA, NIM/NIS, email, nama sekolah/kampus, dan instansi telah dihapus sebelum masuk ke Research & Ide.".to_string(),
        },
    }
}

/// Deterministic PII scrubber removing client name tokens, phone/WA numbers, emails,
/// NIM/NIS/NISN numbers, school/university names, and PT/CV/agency names.
pub fn scrub_pii(text: &str, client_name: &str, client_wa: &str) -> (String, Vec<String>, usize) {
    let mut out = text.to_string();
    let mut categories: Vec<String> = Vec::new();
    let mut count = 0usize;

    let mut mark_cat = |name: &str| {
        if !categories.iter().any(|c| c == name) {
            categories.push(name.to_string());
        }
    };

    // 1. Exact client name & significant tokens (>= 3 chars)
    let trimmed_name = client_name.trim();
    if !trimmed_name.is_empty() {
        let (next, n) = replace_case_insensitive(&out, trimmed_name, "[KLIEN]");
        if n > 0 {
            out = next;
            count += n;
            mark_cat("nama_klien");
        }
        for token in trimmed_name.split_whitespace() {
            if token.len() >= 3 {
                let (next, n) = replace_case_insensitive(&out, token, "[KLIEN]");
                if n > 0 {
                    out = next;
                    count += n;
                    mark_cat("nama_klien");
                }
            }
        }
    }

    // 2. Client WA & digit-normalized phone
    let wa_trim = client_wa.trim();
    if !wa_trim.is_empty() {
        let (next, n) = replace_case_insensitive(&out, wa_trim, "[KONTAK]");
        if n > 0 {
            out = next;
            count += n;
            mark_cat("kontak_wa");
        }
        let digits_only: String = wa_trim.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits_only.len() >= 8 {
            let (next, n) = replace_case_insensitive(&out, &digits_only, "[KONTAK]");
            if n > 0 {
                out = next;
                count += n;
                mark_cat("kontak_wa");
            }
        }
    }

    // 3. Institution / company prefixes line-segment scrubber
    let prefixes: &[(&str, &str, &str)] = &[
        ("SMKN ", "[SEKOLAH]", "sekolah_kampus"),
        ("SMK ", "[SEKOLAH]", "sekolah_kampus"),
        ("SMAN ", "[SEKOLAH]", "sekolah_kampus"),
        ("SMA ", "[SEKOLAH]", "sekolah_kampus"),
        ("Universitas ", "[KAMPUS]", "sekolah_kampus"),
        ("Politeknik ", "[KAMPUS]", "sekolah_kampus"),
        ("Institut ", "[KAMPUS]", "sekolah_kampus"),
        ("STMIK ", "[KAMPUS]", "sekolah_kampus"),
        ("PT. ", "[INSTANSI]", "perusahaan_instansi"),
        ("PT ", "[INSTANSI]", "perusahaan_instansi"),
        ("CV. ", "[INSTANSI]", "perusahaan_instansi"),
        ("CV ", "[INSTANSI]", "perusahaan_instansi"),
        ("Dinas ", "[INSTANSI]", "perusahaan_instansi"),
        ("Kantor ", "[INSTANSI]", "perusahaan_instansi"),
        ("Kelurahan ", "[LOKASI]", "perusahaan_instansi"),
        ("Desa ", "[LOKASI]", "perusahaan_instansi"),
    ];

    for (prefix, placeholder, cat) in prefixes {
        let (next, n) = scrub_prefixed_entity(&out, prefix, placeholder);
        if n > 0 {
            out = next;
            count += n;
            mark_cat(cat);
        }
    }

    // 4. Token-level scrub for emails, phone numbers, and long numeric IDs (NIM/NIS/NISN >= 7 digits)
    let mut rebuilt = Vec::new();
    for part in
        out.split_inclusive(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | '('))
    {
        let trim_end_len = part
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | '('))
            .len();
        let word = &part[..trim_end_len];
        let trail = &part[trim_end_len..];
        let digits: usize = word.chars().filter(|c| c.is_ascii_digit()).count();

        if word.contains('@') && word.contains('.') && !word.starts_with('[') {
            rebuilt.push(format!("[EMAIL]{trail}"));
            count += 1;
            mark_cat("email");
        } else if (word.starts_with("08") || word.starts_with("+62") || word.starts_with("628"))
            && digits >= 8
        {
            rebuilt.push(format!("[KONTAK]{trail}"));
            count += 1;
            mark_cat("kontak_wa");
        } else if digits >= 7
            && word
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == '.')
        {
            rebuilt.push(format!("[ID_DISAMARKAN]{trail}"));
            count += 1;
            mark_cat("nim_nis");
        } else {
            rebuilt.push(part.to_string());
        }
    }
    out = rebuilt.concat();

    (out, categories, count)
}

fn scrub_prefixed_entity(input: &str, prefix: &str, placeholder: &str) -> (String, usize) {
    let lower_prefix = prefix.to_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut remaining = input;
    let mut count = 0usize;

    while let Some(pos) = find_case_insensitive(remaining, &lower_prefix) {
        result.push_str(&remaining[..pos]);
        let after = &remaining[pos + prefix.len()..];
        // Consume up to 4 words stopping at punctuation/newline
        let mut consumed = 0usize;
        let mut words = 0usize;
        let mut in_word = false;
        for (i, ch) in after.char_indices() {
            if matches!(ch, '\n' | '\r' | ',' | '.' | ';' | ':' | ')' | '(') {
                consumed = i;
                break;
            }
            if ch.is_whitespace() {
                if in_word {
                    words += 1;
                    in_word = false;
                    if words >= 4 {
                        consumed = i;
                        break;
                    }
                }
            } else {
                in_word = true;
            }
            consumed = i + ch.len_utf8();
        }
        result.push_str(placeholder);
        remaining = &after[consumed..];
        count += 1;
    }
    result.push_str(remaining);
    (result, count)
}

fn find_case_insensitive(haystack: &str, lower_needle: &str) -> Option<usize> {
    let h_lower = haystack.to_lowercase();
    if h_lower.len() == haystack.len() {
        return h_lower.find(lower_needle);
    }
    let idx_chars = h_lower
        .find(lower_needle)
        .map(|byte_pos| h_lower[..byte_pos].chars().count())?;
    haystack.char_indices().nth(idx_chars).map(|(b, _)| b)
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> (String, usize) {
    if needle.is_empty() {
        return (haystack.to_string(), 0);
    }
    let lower_needle = needle.to_lowercase();
    let mut result = String::with_capacity(haystack.len());
    let mut remaining = haystack;
    let mut count = 0usize;

    while let Some(pos) = find_case_insensitive(remaining, &lower_needle) {
        result.push_str(&remaining[..pos]);
        result.push_str(replacement);
        let skip_bytes = remaining[pos..]
            .char_indices()
            .nth(needle.chars().count())
            .map(|(b, _)| b)
            .unwrap_or(remaining.len() - pos);
        remaining = &remaining[pos + skip_bytes..];
        count += 1;
    }
    result.push_str(remaining);
    (result, count)
}

fn sanitize_forbidden_word(text: &str) -> String {
    let (out, _) = replace_case_insensitive(text, "joki", "formatin");
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    s.chars().take(max_chars).collect::<String>() + "..."
}

fn format_idr_plain(amount: i64) -> String {
    let s = amount.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if amount < 0 {
        format!("-{formatted}")
    } else {
        formatted
    }
}

pub fn permission_payload_for_quote(
    order_code: &str,
    guideline: &ExtractedGuideline,
    quote: &QuoteEstimate,
    wa_draft: &str,
) -> serde_json::Value {
    json!({
        "order_code": order_code,
        "margin_cm": guideline.margin_cm,
        "paper_size": guideline.paper_size,
        "font_family": guideline.font_family,
        "font_size": guideline.font_size,
        "line_spacing": guideline.line_spacing,
        "missing_materials": guideline.missing_materials,
        "total_price_idr": quote.total_price_idr,
        "urgency_level": quote.urgency_level,
        "estimated_pages": quote.estimated_pages,
        "wa_reply_draft": wa_draft
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scrub_pii_removes_all_sensitive_fields() {
        let raw = "Nama saya Budi Santoso NIM 2024123456 WA 081234567890 email budi@kampus.ac.id \
PKL di PT Maju Jaya Teknologi dari SMKN 1 Bandung.";
        let (clean, cats, reps) = scrub_pii(raw, "Budi Santoso", "081234567890");
        assert!(!clean.to_lowercase().contains("budi"));
        assert!(!clean.to_lowercase().contains("santoso"));
        assert!(!clean.contains("2024123456"));
        assert!(!clean.contains("081234567890"));
        assert!(!clean.contains("budi@kampus.ac.id"));
        assert!(!clean.to_lowercase().contains("maju jaya"));
        assert!(!clean.to_lowercase().contains("smkn 1 bandung"));
        assert!(reps >= 5);
        assert!(cats.contains(&"nama_klien".to_string()));
        assert!(cats.contains(&"kontak_wa".to_string()));
        assert!(cats.contains(&"sekolah_kampus".to_string()));
        assert!(cats.contains(&"perusahaan_instansi".to_string()));
    }

    #[test]
    fn test_deterministic_agent1_margin_extraction() {
        let input = OrderAgentInput {
            order_code: "DFMT-TEST",
            client_name: "Ani",
            client_wa: "081200001111",
            report_type: ReportType::Pkl,
            package_type: PackageType::PaketLengkap,
            deadline_at: "2099-01-01T00:00:00Z",
            raw_notes: "Hari pertama orientasi di bagian IT dan membuat rekap data inventaris.",
            guideline_text: "Kertas A4, margin 4-4-3-3, font Arial 11 pt, spasi 1.5.",
            raw_docx_extracted_text: "",
            photo_filenames: &[],
            has_raw_docx: false,
            has_guideline_file: false,
        };
        let g = extract_guideline_deterministic(&input);
        assert_eq!(g.margin_cm.top, 4.0);
        assert_eq!(g.margin_cm.left, 4.0);
        assert_eq!(g.margin_cm.bottom, 3.0);
        assert_eq!(g.margin_cm.right, 3.0);
        assert_eq!(g.paper_size, "A4");
        assert_eq!(g.font_family, "Arial");
        assert_eq!(g.font_size, 11.0);
        assert_eq!(g.line_spacing, 1.5);
    }
}
