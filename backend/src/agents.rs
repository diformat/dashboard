use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    config::Config,
    llm,
    models::{
        AnonymizationReport, DraftChapter, DraftSubsection, ExtractedGuideline,
        FollowupMissingItemDto, FollowupMissingSummaryDto, IdeaType, MarginCm, OrderDto,
        OrderPricingConfig, OrderRevisionDto, OrderStatus, OutlineChapter, OutlineSubsection,
        PackageType, QaChapterCheck, QaChecklistItem, QaIssue, QaReport, QuoteBreakdownItem,
        QuoteEstimate, ReportType,
    },
};

pub struct OrderAgentInput<'a> {
    pub order_code: &'a str,
    pub client_name: &'a str,
    pub client_wa: &'a str,
    pub major: &'a str,
    pub institution_name: &'a str,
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
    pricing: &OrderPricingConfig,
) -> Agent1Result {
    let mut guideline = extract_guideline_deterministic(input);
    let deterministic_missing = guideline.missing_materials.clone();
    let mut used_llm = false;
    let mut llm_wa_draft: Option<String> = None;

    if config.llm_api_key.is_some() && config.llm_base_url.is_some() {
        let sys = "Kamu adalah Agent 1 (Guideline Extractor & Quote Co-pilot) untuk diformat.id. \
Ekstrak aturan panduan format laporan menjadi JSON valid dengan key: \
margin_cm {top,left,bottom,right}, paper_size, font_family, font_size, line_spacing, \
roman_sections[], arabic_start_chapter, required_chapters[], missing_materials[], wa_reply_draft. \
Jika missing_materials tidak kosong, WA draft WAJIB mencantumkan kekurangan tersebut dan DILARANG menulis 'udah lengkap' atau 'sudah lengkap'. \
DILARANG memakai kata 'joki'. Gunakan bahasa Indonesia santai & suportif (lu/kita).";
        let mut meta_lines = String::new();
        if !input.major.trim().is_empty() {
            meta_lines.push_str(&format!("\nJurusan/Prodi: {}", input.major.trim()));
        }
        if !input.institution_name.trim().is_empty() {
            meta_lines.push_str(&format!("\nInstansi: {}", input.institution_name.trim()));
        }
        let usr = format!(
            "Order: {}\nJenis: {}\nPaket: {}{}\nGuideline:\n{}\nCatatan:\n{}\nJumlah foto: {}\nAda docx mentah: {}",
            input.order_code,
            input.report_type.label(),
            input.package_type.label(),
            meta_lines,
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
                let objective: Vec<String> = deterministic_missing
                    .into_iter()
                    .filter(|m| {
                        let ml = m.to_lowercase();
                        ml.contains("buku panduan")
                            || ml.contains("terlalu singkat")
                            || ml.contains("belum diunggah untuk paket rapi")
                    })
                    .collect();
                guideline.missing_materials = merge_missing_items(&miss, &objective);
            }
            llm_wa_draft = parsed.wa_reply_draft.filter(|s| !s.trim().is_empty());
        }
    }

    let quote = calculate_quote_with_config(input, &guideline, pricing);
    let ctx = WaDraftContext {
        order_code: input.order_code,
        client_name: input.client_name,
        report_type: input.report_type,
        package_type: input.package_type,
    };
    let wa_reply_draft = reconcile_wa_reply_draft(
        llm_wa_draft.as_deref(),
        &ctx,
        Some(&guideline),
        Some(&quote),
        &[],
    );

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
    let guideline_lower = input.guideline_text.to_lowercase();
    let raw_notes_lower = input.raw_notes.to_lowercase();

    let margin_cm = parse_margins(&guideline_lower)
        .or_else(|| parse_margins(&raw_notes_lower))
        .unwrap_or(MarginCm {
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

    let combined_notes =
        format!("{}\n{}", input.raw_notes, input.raw_docx_extracted_text).to_lowercase();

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
    } else if !has_any_keyword(
        &combined_notes,
        &["caption", "keterangan foto", "gambar 1", "foto 1"],
    ) {
        missing_materials.push(format!(
            "Caption/keterangan tanggal untuk {} foto kegiatan yang dilampirkan",
            input.photo_filenames.len()
        ));
    }
    let has_supervisor = has_any_keyword(&combined_notes, &["pembimbing", "dosen", "kepala"]);
    let has_supervisor_id = has_any_keyword(&combined_notes, &["nip", "nuptk", "nidn"]);
    if !(has_supervisor && has_supervisor_id) {
        missing_materials.push(
            "Nama & NIP/NUPTK pembimbing / penandatangan halaman pengesahan belum lengkap"
                .to_string(),
        );
    }
    if matches!(
        input.report_type,
        ReportType::Pkl | ReportType::Kkn | ReportType::Lpj
    ) && !has_any_keyword(&combined_notes, &["alamat", "struktur", "visi", "profil"])
    {
        missing_materials.push(
            "Profil singkat, alamat lengkap, & struktur instansi/lokasi belum tercantum"
                .to_string(),
        );
    }
    if input.report_type == ReportType::Lpj
        && !has_any_keyword(
            &combined_notes,
            &[
                "anggaran",
                "rp ",
                "biaya",
                "pengeluaran",
                "pemasukan",
                "nota",
            ],
        )
    {
        missing_materials.push(
            "Rincian nominal realisasi anggaran & bukti nota transaksi belum dilampirkan"
                .to_string(),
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

fn has_any_keyword(haystack_lower: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|kw| haystack_lower.contains(kw))
}

fn parse_margins(lower: &str) -> Option<MarginCm> {
    // Pattern 1: "4-4-3-3" or "4 - 4 - 3 - 3" or "4,4,3,3"
    let compact = lower
        .replace(" - ", "-")
        .replace(" -", "-")
        .replace("- ", "-")
        .replace(" , ", ",")
        .replace(", ", ",");
    let tokens: Vec<&str> = compact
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

fn is_word_boundary_match(text: &str, start: usize, len: usize) -> bool {
    let before_ok = text[..start]
        .chars()
        .next_back()
        .map(|c| !c.is_alphanumeric())
        .unwrap_or(true);
    let after_ok = text[start + len..]
        .chars()
        .next()
        .map(|c| !c.is_alphanumeric())
        .unwrap_or(true);
    before_ok && after_ok
}

fn extract_number_after_keyword(text: &str, keywords: &[&str]) -> Option<f64> {
    for kw in keywords {
        let mut search_from = 0usize;
        while let Some(rel) = text[search_from..].find(kw) {
            let idx = search_from + rel;
            search_from = idx + kw.len();
            if !is_word_boundary_match(text, idx, kw.len()) {
                continue;
            }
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
    calculate_quote_with_config(input, guideline, &OrderPricingConfig::default())
}

pub fn calculate_quote_with_config(
    input: &OrderAgentInput<'_>,
    guideline: &ExtractedGuideline,
    pricing: &OrderPricingConfig,
) -> QuoteEstimate {
    let base_price_idr: i64 = match input.package_type {
        PackageType::PaketRapi => pricing.paket_rapi_base_idr,
        PackageType::PaketLengkap => pricing.paket_lengkap_base_idr,
    };

    let combined_words = input.raw_notes.split_whitespace().count()
        + input.raw_docx_extracted_text.split_whitespace().count();
    let base_pages = (guideline.required_chapters.len() as i64 * 3) + 6;
    let content_pages = (combined_words as i64 / 220).max(0);
    let estimated_pages = (base_pages + content_pages).clamp(10, 120);

    let step = pricing.extra_page_step.max(1);
    let extra_page_tiers =
        ((estimated_pages - pricing.base_pages_included).max(0) + (step - 1)) / step;
    let extra_chapters =
        (guideline.required_chapters.len() as i64 - pricing.base_chapters_included).max(0);
    let complexity_fee_idr = (extra_page_tiers * pricing.extra_page_fee_idr)
        + (extra_chapters * pricing.extra_chapter_fee_idr);

    let hours_left = DateTime::parse_from_rfc3339(input.deadline_at)
        .map(|dt| (dt.with_timezone(&Utc) - Utc::now()).num_hours())
        .unwrap_or(120);

    let (urgency_level, urgency_multiplier) = if hours_left <= pricing.express_max_hours {
        ("express".to_string(), pricing.express_multiplier.max(0.0))
    } else if hours_left <= pricing.priority_max_hours {
        (
            "prioritas".to_string(),
            pricing.priority_multiplier.max(0.0),
        )
    } else {
        ("reguler".to_string(), 0.0)
    };

    let subtotal = base_price_idr + complexity_fee_idr;
    let unit = pricing.rounding_unit_idr.max(1);
    let urgency_fee_idr =
        (((subtotal as f64) * urgency_multiplier) / (unit as f64)).round() as i64 * unit;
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

pub struct WaDraftContext<'a> {
    pub order_code: &'a str,
    pub client_name: &'a str,
    pub report_type: ReportType,
    pub package_type: PackageType,
}

fn normalize_item_key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn core_item_text(s: &str) -> &str {
    s.rsplit_once(": ")
        .map(|(_, tail)| tail)
        .unwrap_or(s)
        .trim()
}

pub fn merge_missing_items(primary: &[String], extra: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut keys: Vec<String> = Vec::new();

    for raw in primary.iter().chain(extra.iter()) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = normalize_item_key(trimmed);
        let core_key = normalize_item_key(core_item_text(trimmed));
        if key.is_empty() {
            continue;
        }
        let dup = keys.iter().any(|existing| {
            existing == &key
                || (core_key.len() >= 12 && existing.contains(&core_key))
                || (existing.len() >= 12 && key.contains(existing.as_str()))
        });
        if !dup {
            keys.push(key);
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn collect_outline_confirmation_items(outline: &[OutlineChapter]) -> Vec<String> {
    let mut raw_items = Vec::new();
    for ch in outline {
        for sub in &ch.subsections {
            let prefix = if sub.title.trim().is_empty() {
                ch.title.trim()
            } else {
                sub.title.trim()
            };
            for item in &sub.needs_confirmation_items {
                let cleaned = item.trim();
                if cleaned.is_empty() {
                    continue;
                }
                let formatted = if !prefix.is_empty()
                    && !cleaned.to_lowercase().contains(&prefix.to_lowercase())
                {
                    format!("{prefix}: {cleaned}")
                } else {
                    cleaned.to_string()
                };
                raw_items.push(formatted);
            }
        }
    }
    merge_missing_items(&raw_items, &[])
}

pub fn collect_qa_confirmation_items(qa: &QaReport) -> Vec<String> {
    let mut raw_items = Vec::new();
    for marker in &qa.confirmation_markers {
        let mut body = marker.issue.trim();
        if let Some(rest) = body
            .strip_prefix("[PERLU KONFIRMASI KLIEN:")
            .or_else(|| body.strip_prefix("[PERLU KONFIRMASI KLIEN"))
        {
            body = rest.trim().trim_end_matches(']').trim();
        }
        if body.is_empty() {
            continue;
        }
        let loc = marker.location.trim();
        let formatted = if !loc.is_empty() && !body.to_lowercase().contains(&loc.to_lowercase()) {
            format!("{loc}: {body}")
        } else {
            body.to_string()
        };
        raw_items.push(formatted);
    }
    merge_missing_items(&raw_items, &[])
}

fn find_ascii_ci(haystack: &str, needle_upper: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle_upper.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return None;
    }
    hb.windows(nb.len()).position(|win| {
        win.iter()
            .zip(nb.iter())
            .all(|(h, n)| h.to_ascii_uppercase() == *n)
    })
}

pub fn collect_draft_confirmation_items(draft_sections: &[DraftChapter]) -> Vec<String> {
    let mut raw_items = Vec::new();
    let marker = "[PERLU KONFIRMASI KLIEN";

    for ch in draft_sections {
        for sub in &ch.subsections {
            let loc = if sub.title.trim().is_empty() {
                ch.title.trim().to_string()
            } else if ch.title.trim().is_empty() {
                sub.title.trim().to_string()
            } else {
                format!("{} → {}", ch.title.trim(), sub.title.trim())
            };

            for p in &sub.paragraphs {
                let mut rest = p.as_str();
                while let Some(idx) = find_ascii_ci(rest, marker) {
                    let after = &rest[idx..];
                    let end = after.find(']').map(|i| i + 1).unwrap_or(after.len());
                    let inner = after[marker.len()..end]
                        .trim_end_matches(']')
                        .trim_start_matches(':')
                        .trim();
                    if !inner.is_empty() {
                        let formatted = if !loc.is_empty()
                            && !inner.to_lowercase().contains(&loc.to_lowercase())
                        {
                            format!("{loc}: {inner}")
                        } else {
                            inner.to_string()
                        };
                        raw_items.push(formatted);
                    }
                    rest = &after[end..];
                }
            }
        }
    }

    merge_missing_items(&raw_items, &[])
}

fn collect_qa_all_missing_items(qa: &QaReport) -> Vec<String> {
    let mut raw_items = collect_qa_confirmation_items(qa);
    for ch in &qa.chapter_completeness {
        if !ch.present {
            let req = ch.required_chapter.trim();
            if !req.is_empty() {
                raw_items.push(format!("Bab wajib belum ada: {req}"));
            }
        }
    }
    merge_missing_items(&raw_items, &[])
}

fn humanize_placeholder_key(raw: &str) -> String {
    let mut text = raw.trim();
    const TECH_PREFIXES: &[&str] = &[
        "narasi.", "field.", "var.", "text.", "data.", "isi.", "teks.",
    ];
    for prefix in TECH_PREFIXES {
        if text.len() > prefix.len()
            && text.is_char_boundary(prefix.len())
            && text[..prefix.len()].eq_ignore_ascii_case(prefix)
        {
            let rest = text[prefix.len()..].trim();
            if !rest.is_empty() {
                text = rest;
                break;
            }
        }
    }
    text.replace(['.', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_leading_marker(raw: &str) -> &str {
    let trimmed = raw.trim();
    let marker = "[PERLU KONFIRMASI KLIEN";
    if let Some(idx) = find_ascii_ci(trimmed, marker) {
        if idx == 0 {
            let after = &trimmed[marker.len()..];
            let without_colon = after.trim_start().strip_prefix(':').unwrap_or(after).trim();
            return without_colon
                .strip_suffix(']')
                .unwrap_or(without_colon)
                .trim();
        }
    }
    trimmed
}

fn humanize_client_item_text(raw: &str) -> String {
    let mut working = strip_leading_marker(raw).to_string();

    // If the item starts with "{{placeholder}} — description", show just the clean description.
    if working.starts_with("{{") {
        if let Some(close_idx) = working.find("}}") {
            let after_raw = working[close_idx + 2..].trim_start();
            let mut chars = after_raw.chars();
            if let Some(sep) = chars.next() {
                if matches!(sep, '—' | '–' | '-' | ':') {
                    let desc = chars.as_str().trim();
                    if !desc.is_empty() {
                        working = desc.to_string();
                    }
                }
            }
        }
    }

    // Replace any remaining inline {{placeholder}} spans with readable text.
    let mut replaced = String::with_capacity(working.len());
    let mut rest = working.as_str();
    while let Some(open_idx) = rest.find("{{") {
        replaced.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 2..];
        let Some(close_idx) = after_open.find("}}") else {
            replaced.push_str(&rest[open_idx..]);
            rest = "";
            break;
        };
        let key = &after_open[..close_idx];
        let readable = humanize_placeholder_key(key);
        if !readable.is_empty() {
            replaced.push_str(&readable);
        }
        rest = &after_open[close_idx + 2..];
    }
    replaced.push_str(rest);

    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");

    let mut chars = collapsed.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if first.is_lowercase() {
        let mut out = String::with_capacity(collapsed.len());
        out.extend(first.to_uppercase());
        out.push_str(chars.as_str());
        out
    } else {
        collapsed
    }
}

fn split_section_and_body(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    let Some((left, right)) = trimmed.split_once(": ") else {
        return (None, trimmed.to_string());
    };
    let left_trimmed = left.trim();
    let right_trimmed = right.trim();
    if left_trimmed.is_empty()
        || left_trimmed.chars().count() > 80
        || right_trimmed.is_empty()
        || left_trimmed.contains("{{")
        || left_trimmed.contains("}}")
        || left_trimmed.ends_with('.')
        || left_trimmed.ends_with('?')
        || left_trimmed.ends_with('!')
    {
        return (None, trimmed.to_string());
    }

    let left_lower = left_trimmed.to_lowercase();
    if left_lower == "bab wajib belum ada" {
        return (
            Some("Bab Wajib Belum Ada".to_string()),
            right_trimmed.to_string(),
        );
    }

    const ACTION_PREFIXES: &[&str] = &[
        "konfirmasi ",
        "mohon ",
        "tolong ",
        "belum ",
        "perlu ",
        "pastikan ",
        "lengkapi ",
        "kirim ",
        "unggah ",
        "upload ",
        "lampirkan ",
        "isi ",
    ];
    if ACTION_PREFIXES
        .iter()
        .any(|prefix| left_lower.starts_with(prefix))
    {
        return (None, trimmed.to_string());
    }

    let section_title = left_trimmed.replace(" → ", " — ").trim().to_string();
    (Some(section_title), right_trimmed.to_string())
}

fn format_grouped_missing_items(items: &[String]) -> (String, usize) {
    let mut sections: Vec<(String, String, Vec<String>, Vec<String>)> = Vec::new();
    let mut general_items: Vec<String> = Vec::new();
    let mut general_keys: Vec<String> = Vec::new();

    for raw in items {
        let (section, raw_body) = split_section_and_body(raw);
        let body = humanize_client_item_text(&raw_body);
        if body.is_empty() {
            continue;
        }
        let body_key = normalize_item_key(&body);
        if body_key.is_empty() {
            continue;
        }

        if let Some(title) = section {
            let sec_key = title.to_lowercase();
            if let Some((_, _, bodies, keys)) =
                sections.iter_mut().find(|(k, _, _, _)| k == &sec_key)
            {
                if !keys.contains(&body_key) {
                    keys.push(body_key);
                    bodies.push(body);
                }
            } else {
                sections.push((sec_key, title, vec![body], vec![body_key]));
            }
        } else if !general_keys.contains(&body_key) {
            general_keys.push(body_key);
            general_items.push(body);
        }
    }

    if sections.is_empty() {
        let total = general_items.len();
        let lines: Vec<String> = general_items
            .into_iter()
            .enumerate()
            .map(|(idx, body)| format!("{}. {body}", idx + 1))
            .collect();
        return (lines.join("\n"), total);
    }

    if !general_items.is_empty() {
        sections.push((
            "__general__".to_string(),
            "Data Umum & Lampiran".to_string(),
            general_items,
            general_keys,
        ));
    }

    let mut num = 0usize;
    let mut blocks: Vec<String> = Vec::with_capacity(sections.len());
    for (_, title, bodies, _) in sections {
        let mut block_lines = Vec::with_capacity(bodies.len() + 1);
        block_lines.push(format!("*{title}*"));
        for body in bodies {
            num += 1;
            block_lines.push(format!("{num}. {body}"));
        }
        blocks.push(block_lines.join("\n"));
    }

    (blocks.join("\n\n"), num)
}

pub fn compose_post_deal_followup_wa(
    client_name: &str,
    order_code: &str,
    report_type: ReportType,
    unresolved_items: &[String],
    source_revision_number: Option<i64>,
) -> Option<String> {
    let cleaned = merge_missing_items(unresolved_items, &[]);
    if cleaned.is_empty() {
        return None;
    }
    let (list, count) = format_grouped_missing_items(&cleaned);
    if count == 0 {
        return None;
    }
    let report_label = report_type.label();

    if let Some(rev_num) = source_revision_number {
        Some(format!(
            "Halo kak {client_name}! 👋\n\nUpdate revisi laporan {report_label} ({order_code}) — dari pengecekan versi sebelumnya (Rev #{rev_num}), masih ada *{count} data* yang perlu dilengkapi supaya dokumennya bisa langsung kita finalisasi tanpa bagian kosong:\n\n{list}\n\nBoleh langsung dibalas di chat ini (bisa sebutkan nomornya atau kirim bertahap) beserta file tambahannya ya kak, biar langsung kita lengkapi! 🙏"
        ))
    } else {
        Some(format!(
            "Halo kak {client_name}! 👋\n\nUpdate pengerjaan laporan {report_label} ({order_code}) — supaya penyusunan dokumennya lancar dan nggak ada bagian yang masih kosong, boleh bantu lengkapi *{count} data* berikut ya kak:\n\n{list}\n\nBoleh langsung dibalas di chat ini (bisa sebutkan nomornya atau kirim bertahap) beserta file tambahannya ya kak, biar langsung kita masukkan ke dokumen! 🙏"
        ))
    }
}

fn stable_missing_item_id(label: &str) -> String {
    let norm = normalize_item_key(label);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in norm.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("mi-{hash:016x}")
}

fn normalize_ws_lower(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn split_text_chunks(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    for line in text.lines() {
        let trimmed_line = line.trim();
        if trimmed_line.is_empty() {
            continue;
        }
        for part in trimmed_line.split(". ") {
            for sub in part.split("; ") {
                let cleaned = sub.trim().trim_end_matches('.');
                if !cleaned.is_empty() {
                    chunks.push(cleaned.to_string());
                }
            }
        }
    }
    chunks
}

fn compute_added_text_delta(current: &str, snapshot: &str) -> String {
    let snap_chunks: Vec<String> = split_text_chunks(snapshot)
        .into_iter()
        .map(|c| normalize_ws_lower(&c))
        .filter(|c| !c.is_empty())
        .collect();
    let snap_set: HashSet<&str> = snap_chunks.iter().map(|s| s.as_str()).collect();
    let snap_long: Vec<&str> = snap_chunks
        .iter()
        .map(|s| s.as_str())
        .filter(|s| s.len() >= 12)
        .collect();

    let mut added = Vec::new();
    for chunk in split_text_chunks(current) {
        let norm = normalize_ws_lower(&chunk);
        if norm.is_empty() || snap_set.contains(norm.as_str()) {
            continue;
        }
        let contained_in_snap = snap_long.iter().any(|s| s.contains(&norm));
        if !contained_in_snap {
            added.push(chunk);
        }
    }
    added.join("\n")
}

fn contains_date_value(s: &str) -> bool {
    let has_digit = s.chars().any(|c| c.is_ascii_digit());
    if !has_digit {
        return false;
    }

    let months = [
        "januari",
        "februari",
        "maret",
        "april",
        "mei",
        "juni",
        "juli",
        "agustus",
        "september",
        "oktober",
        "november",
        "desember",
        "jan ",
        "feb ",
        "mar ",
        "apr ",
        "agu ",
        "sep ",
        "okt ",
        "nov ",
        "des ",
    ];
    if months.iter().any(|m| s.contains(m)) {
        return true;
    }

    if s.contains("tanggal") {
        return true;
    }

    // Match simple numeric date separators: d/m/y or d-m-y
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'/' || bytes[j] == b'-') {
                let sep = bytes[j];
                let k_start = j + 1;
                let mut k = k_start;
                while k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k > k_start && k < bytes.len() && bytes[k] == sep {
                    let m_start = k + 1;
                    let mut m = m_start;
                    while m < bytes.len() && bytes[m].is_ascii_digit() {
                        m += 1;
                    }
                    if m > m_start {
                        return true;
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }

    false
}

fn evaluate_missing_item_resolution(
    label: &str,
    order: &OrderDto,
    origin_rev: Option<&OrderRevisionDto>,
    added_delta: &str,
) -> Option<String> {
    let photo_count = order
        .files
        .iter()
        .filter(|f| f.file_kind == "photo")
        .count();
    let raw_docx_count = order
        .files
        .iter()
        .filter(|f| f.file_kind == "raw_docx")
        .count();
    let guideline_file_count = order
        .files
        .iter()
        .filter(|f| f.file_kind == "guideline")
        .count();

    let combined_notes =
        format!("{}\n{}", order.raw_notes, order.raw_docx_extracted_text).to_lowercase();
    let delta_lower = added_delta.to_lowercase();
    let label_lower = label.to_lowercase();
    let core_lower = core_item_text(label).to_lowercase();

    let (prev_photos, prev_raw_docx, prev_guideline) = match origin_rev {
        Some(rev) => (
            rev.client_files
                .iter()
                .filter(|f| f.file_kind == "photo")
                .count(),
            rev.client_files
                .iter()
                .filter(|f| f.file_kind == "raw_docx")
                .count(),
            rev.client_files
                .iter()
                .filter(|f| f.file_kind == "guideline")
                .count(),
        ),
        None => (0, 0, 0),
    };

    // 1. Missing required chapter
    if let Some(req_raw) = label_lower.strip_prefix("bab wajib belum ada:") {
        let req_norm = req_raw.trim();
        let req_prefix = req_norm
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(ref draft_sections) = order.draft_sections {
            let present = draft_sections.iter().any(|s| {
                let s_norm = s.title.to_lowercase();
                s_norm.contains(req_norm)
                    || (!req_prefix.is_empty() && s_norm.contains(&req_prefix))
            });
            if present {
                return Some("BAB sudah tersedia di draft terbaru".to_string());
            }
        }
        return None;
    }

    // 2. Caption / keterangan foto
    if has_any_keyword(
        &core_lower,
        &[
            "caption",
            "keterangan foto",
            "keterangan tanggal dan aktivitas tiap foto",
        ],
    ) || (core_lower.contains("foto")
        && has_any_keyword(&core_lower, &["keterangan", "deskripsi", "caption"]))
    {
        let resolved_in_notes = has_any_keyword(
            &combined_notes,
            &[
                "caption",
                "keterangan foto",
                "gambar 1",
                "gambar 2",
                "foto 1",
                "foto 2",
                "lampiran 1",
            ],
        );
        let resolved_in_delta = origin_rev.is_some()
            && delta_lower.len() >= 15
            && has_any_keyword(&delta_lower, &["foto", "gambar", "caption", "dokumentasi"]);
        if resolved_in_notes || resolved_in_delta {
            return Some("Keterangan/caption foto sudah tercatat di catatan".to_string());
        }
        return None;
    }

    // 3. Foto kegiatan / dokumentasi
    if (core_lower.contains("foto") || core_lower.contains("dokumentasi kegiatan"))
        && !has_any_keyword(
            &core_lower,
            &[
                "caption",
                "keterangan",
                "daftar gambar",
                "daftar tabel",
                "nomor tabel",
            ],
        )
    {
        let satisfied = match origin_rev {
            Some(_) if prev_photos > 0 => photo_count > prev_photos,
            _ => photo_count > 0,
        };
        if satisfied {
            return Some(format!("Foto kegiatan sudah diunggah ({photo_count} file)"));
        }
        return None;
    }

    // 4. File .docx mentah
    if has_any_keyword(
        &core_lower,
        &[".docx", "docx mentah", "naskah mentah", "file word mentah"],
    ) {
        let satisfied = match origin_rev {
            Some(_) if prev_raw_docx > 0 => raw_docx_count > prev_raw_docx,
            _ => raw_docx_count > 0,
        };
        if satisfied {
            return Some("File dokumen mentah (.docx/teks) sudah diunggah".to_string());
        }
        return None;
    }

    // 5. Buku panduan / pedoman format
    if has_any_keyword(&core_lower, &["panduan", "pedoman"]) && !core_lower.contains("bab wajib") {
        let satisfied = match origin_rev {
            Some(rev) => {
                guideline_file_count > prev_guideline
                    || (order.guideline_text.trim().len() >= 15
                        && order.guideline_text.trim() != rev.guideline_text_snapshot.trim())
            }
            None => guideline_file_count > 0 || order.guideline_text.trim().len() >= 15,
        };
        if satisfied {
            return Some("File/teks buku panduan format sudah tersedia".to_string());
        }
        return None;
    }

    // 6. Catatan mentah / logbook kosong atau singkat
    if has_any_keyword(&core_lower, &["catatan mentah", "logbook"])
        && has_any_keyword(&core_lower, &["kosong", "singkat", "belum"])
    {
        let long_enough =
            order.raw_notes.trim().len() >= 40 || order.raw_docx_extracted_text.trim().len() >= 40;
        let satisfied = match origin_rev {
            Some(rev) => {
                let prev_long = rev.raw_notes_snapshot.trim().len() >= 40
                    || rev.raw_docx_extracted_text_snapshot.trim().len() >= 40;
                if prev_long {
                    long_enough && delta_lower.len() >= 30
                } else {
                    long_enough
                }
            }
            None => long_enough,
        };
        if satisfied {
            return Some("Catatan mentah/logbook kegiatan sudah diisi".to_string());
        }
        return None;
    }

    // 7. Pembimbing & NIP / NIDN / NUPTK
    if (has_any_keyword(&core_lower, &["nip", "nidn", "nuptk", "pengesahan"])
        && has_any_keyword(
            &core_lower,
            &[
                "pembimbing",
                "dosen",
                "penguji",
                "penandatangan",
                "nip",
                "nidn",
                "nuptk",
            ],
        ))
        || (core_lower.contains("pembimbing")
            && !core_lower.contains("ucapan terima kasih")
            && !core_lower.contains("terima kasih"))
    {
        let has_supervisor = has_any_keyword(
            &combined_notes,
            &[
                "pembimbing",
                "dosen",
                "penguji",
                "kepala",
                "kaprodi",
                "dekan",
                "guru",
                "mentor",
            ],
        );
        let has_id = has_any_keyword(&combined_notes, &["nip", "nuptk", "nidn"]);
        let asks_id = has_any_keyword(&core_lower, &["nip", "nidn", "nuptk"]);
        let satisfied = if asks_id {
            has_supervisor && has_id
        } else {
            has_supervisor
        };
        if satisfied {
            return Some("Data pembimbing & NIP/NIDN/NUPTK sudah terisi di catatan".to_string());
        }
        return None;
    }

    // 8. Profil / alamat / struktur / visi misi instansi
    let asks_alamat = core_lower.contains("alamat");
    let asks_struktur = core_lower.contains("struktur");
    let asks_visi = core_lower.contains("visi") || core_lower.contains("misi");
    let asks_profil = core_lower.contains("profil") || core_lower.contains("instansi");
    let aspect_count = [asks_alamat, asks_struktur, asks_visi, asks_profil]
        .iter()
        .filter(|&&b| b)
        .count();
    if aspect_count > 0 {
        let satisfied = if aspect_count > 1 {
            has_any_keyword(
                &combined_notes,
                &["alamat", "jl.", "jalan ", "struktur", "visi", "profil"],
            )
        } else if asks_alamat {
            has_any_keyword(
                &combined_notes,
                &["alamat", "jl.", "jalan ", "kec.", "kab.", "rt ", "rw "],
            )
        } else if asks_struktur {
            has_any_keyword(
                &combined_notes,
                &[
                    "struktur",
                    "bagan",
                    "organisasi",
                    "direktur",
                    "manajer",
                    "divisi",
                ],
            )
        } else if asks_visi {
            has_any_keyword(&combined_notes, &["visi", "misi"])
        } else {
            has_any_keyword(
                &combined_notes,
                &["profil", "sejarah", "berdiri", "bergerak di bidang"],
            )
        };
        if satisfied {
            return Some("Profil/alamat/struktur instansi sudah terisi di catatan".to_string());
        }
        return None;
    }

    // 9. Anggaran / nota / biaya (LPJ)
    if has_any_keyword(
        &core_lower,
        &[
            "anggaran",
            "nota",
            "realisasi",
            "pemasukan",
            "pengeluaran",
            "biaya",
        ],
    ) {
        if has_any_keyword(
            &combined_notes,
            &[
                "anggaran",
                "rp ",
                "rp.",
                "biaya",
                "pengeluaran",
                "pemasukan",
                "nota",
                "kwitansi",
            ],
        ) {
            return Some("Rincian anggaran/biaya sudah terisi di catatan".to_string());
        }
        return None;
    }

    // 10. NIM / NIS / NISN
    if has_any_keyword(&core_lower, &["nim", "nis", "nisn"]) {
        let target = if origin_rev.is_some() {
            delta_lower.as_str()
        } else {
            combined_notes.as_str()
        };
        if has_any_keyword(target, &["nim", "nis", "nisn"])
            && target.chars().any(|c| c.is_ascii_digit())
        {
            return Some("Identitas NIM/NIS sudah terisi di catatan".to_string());
        }
        return None;
    }

    // 11. Tanggal / jadwal / periode / pengesahan tanggal
    if has_any_keyword(
        &core_lower,
        &["tanggal", "periode", "jadwal", "waktu pelaksanaan"],
    ) && !core_lower.contains("foto")
    {
        let target = if origin_rev.is_some() {
            delta_lower.as_str()
        } else {
            combined_notes.as_str()
        };
        if contains_date_value(target) {
            return Some("Informasi tanggal/periode sudah diisi di catatan".to_string());
        }
        return None;
    }

    // 12. General Revision-Delta Keyword / Key-Value match for custom QA/Draft items
    if let Some(rev) = origin_rev {
        if !delta_lower.is_empty() {
            let stopwords = [
                "yang",
                "untuk",
                "dari",
                "pada",
                "dengan",
                "belum",
                "masih",
                "kosong",
                "data",
                "klien",
                "perlu",
                "konfirmasi",
                "lengkapi",
                "bagian",
                "kegiatan",
                "laporan",
                "dokumen",
                "sesuai",
                "panduan",
                "berikut",
                "tiap",
                "atau",
                "serta",
                "bisa",
                "akan",
                "oleh",
                "dalam",
                "tidak",
                "ada",
                "sudah",
                "udah",
                "secara",
                "daftar",
                "file",
                "bab",
                "subbab",
                "penanda",
                "kuning",
                "mohon",
                "tolong",
                "bantu",
                "terkait",
                "final",
                "halaman",
                "nama",
                "lengkap",
            ];
            let mut tokens: Vec<&str> = Vec::new();
            for tok in core_lower.split(|c: char| !c.is_alphanumeric()) {
                if tok.len() >= 4 && !stopwords.contains(&tok) && !tokens.contains(&tok) {
                    tokens.push(tok);
                }
            }
            if !tokens.is_empty() {
                let matched = tokens.iter().filter(|t| delta_lower.contains(**t)).count();
                let has_kv_match = delta_lower.lines().any(|line| {
                    let sep_pos = line.find(':').or_else(|| line.find('='));
                    if let Some(pos) = sep_pos {
                        let lhs = &line[..pos];
                        let rhs = line[pos + 1..].trim();
                        rhs.len() >= 2 && tokens.iter().any(|t| lhs.contains(*t))
                    } else {
                        false
                    }
                });
                let single_match = tokens.len() == 1
                    && matched == 1
                    && delta_lower
                        .lines()
                        .any(|l| l.contains(tokens[0]) && l.trim().len() >= tokens[0].len() + 6);
                let multi_match = tokens.len() >= 2 && matched >= 2 && matched * 2 >= tokens.len();

                if single_match || multi_match || has_kv_match {
                    return Some(format!(
                        "Terdeteksi di data terbaru sejak Rev #{}",
                        rev.revision_number
                    ));
                }
            }
        }
    }

    None
}

struct MissingCandidate<'a> {
    label: String,
    source_kind: &'static str,
    source_label: String,
    origin_rev: Option<&'a OrderRevisionDto>,
}

fn push_unique_candidate<'a>(
    candidates: &mut Vec<MissingCandidate<'a>>,
    keys: &mut Vec<String>,
    label: String,
    source_kind: &'static str,
    source_label: String,
    origin_rev: Option<&'a OrderRevisionDto>,
) {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return;
    }
    let key = normalize_item_key(trimmed);
    let core_key = normalize_item_key(core_item_text(trimmed));
    if key.is_empty() {
        return;
    }
    let dup = keys.iter().any(|existing| {
        existing == &key
            || (core_key.len() >= 12 && existing.contains(&core_key))
            || (existing.len() >= 12 && key.contains(existing.as_str()))
    });
    if !dup {
        keys.push(key);
        candidates.push(MissingCandidate {
            label: trimmed.to_string(),
            source_kind,
            source_label,
            origin_rev,
        });
    }
}

fn rev_snapshot_differs(order: &OrderDto, rev: &OrderRevisionDto) -> bool {
    let live_client_files = order
        .files
        .iter()
        .filter(|f| f.file_kind != "qa_preview")
        .count();
    order.raw_notes != rev.raw_notes_snapshot
        || order.guideline_text != rev.guideline_text_snapshot
        || order.raw_docx_extracted_text != rev.raw_docx_extracted_text_snapshot
        || live_client_files != rev.client_files.len()
}

pub fn compute_order_followup_missing(
    order: &OrderDto,
    revisions: &[OrderRevisionDto],
) -> FollowupMissingSummaryDto {
    let latest_qa_rev = revisions.iter().find(|r| r.qa_report.is_some());
    let latest_draft_rev = revisions
        .iter()
        .find(|r| r.draft_sections.as_ref().is_some_and(|d| !d.is_empty()));
    let has_revision_event = revisions.iter().any(|r| {
        matches!(
            r.trigger_event.as_str(),
            "status_reverted" | "docx_replaced" | "source_updated"
        )
    }) || revisions.len() > 1;

    let mut candidates: Vec<MissingCandidate<'_>> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut checked_revision_number: Option<i64> = None;

    if let Some(ref live_qa) = order.qa_report {
        let baseline_rev = latest_qa_rev;
        let is_revised = baseline_rev.is_some_and(|rev| {
            order.status.stage_index() < OrderStatus::QaReview.stage_index()
                || has_revision_event
                || rev_snapshot_differs(order, rev)
        });
        let (qa_kind, qa_label, qa_origin) = if is_revised {
            if let Some(rev) = baseline_rev {
                checked_revision_number = Some(rev.revision_number);
                (
                    "revision_qa",
                    format!("Log Rev #{} · QA", rev.revision_number),
                    Some(rev),
                )
            } else {
                ("qa", "Audit QA".to_string(), None)
            }
        } else if let Some(rev) = baseline_rev {
            (
                "qa",
                format!("Audit QA · Rev #{}", rev.revision_number),
                Some(rev),
            )
        } else {
            ("qa", "Audit QA".to_string(), None)
        };
        for item in collect_qa_all_missing_items(live_qa) {
            push_unique_candidate(
                &mut candidates,
                &mut keys,
                item,
                qa_kind,
                qa_label.clone(),
                qa_origin,
            );
        }
        if let Some(ref draft) = order.draft_sections {
            let (d_kind, d_label) = match (is_revised, baseline_rev) {
                (true, Some(rev)) => (
                    "revision_draft",
                    format!("Log Rev #{} · Draft", rev.revision_number),
                ),
                _ => ("draft", "Draft Terbaru".to_string()),
            };
            for item in collect_draft_confirmation_items(draft) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    d_kind,
                    d_label.clone(),
                    baseline_rev,
                );
            }
        }
    } else if let Some(rev) = latest_qa_rev {
        checked_revision_number = Some(rev.revision_number);
        if let Some(ref qa) = rev.qa_report {
            for item in collect_qa_all_missing_items(qa) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "revision_qa",
                    format!("Log Rev #{} · QA", rev.revision_number),
                    Some(rev),
                );
            }
        }
        if let Some(ref rev_draft) = rev.draft_sections {
            for item in collect_draft_confirmation_items(rev_draft) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "revision_draft",
                    format!("Log Rev #{} · Draft", rev.revision_number),
                    Some(rev),
                );
            }
        }
        if let Some(ref live_draft) = order.draft_sections {
            for item in collect_draft_confirmation_items(live_draft) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "draft",
                    "Draft Terbaru".to_string(),
                    None,
                );
            }
        }
    } else if let Some(rev) = latest_draft_rev {
        checked_revision_number = Some(rev.revision_number);
        if let Some(ref rev_draft) = rev.draft_sections {
            for item in collect_draft_confirmation_items(rev_draft) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "revision_draft",
                    format!("Log Rev #{} · Draft", rev.revision_number),
                    Some(rev),
                );
            }
        }
        if let Some(ref live_draft) = order.draft_sections {
            for item in collect_draft_confirmation_items(live_draft) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "draft",
                    "Draft Terbaru".to_string(),
                    None,
                );
            }
        }
    } else {
        if let Some(ref draft) = order.draft_sections {
            for item in collect_draft_confirmation_items(draft) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "draft",
                    "Draft".to_string(),
                    None,
                );
            }
        }
        if let Some(ref outline) = order.outline {
            for item in collect_outline_confirmation_items(outline) {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "outline",
                    "Outline".to_string(),
                    None,
                );
            }
        }
        if let Some(ref guideline) = order.extracted_guideline {
            for item in &guideline.missing_materials {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item.clone(),
                    "guideline",
                    "Panduan & Bahan".to_string(),
                    None,
                );
            }
        } else {
            let photo_filenames: Vec<String> = order
                .files
                .iter()
                .filter(|f| f.file_kind == "photo")
                .map(|f| f.filename.clone())
                .collect();
            let live_g = extract_guideline_deterministic(&OrderAgentInput {
                order_code: &order.order_code,
                client_name: &order.client_name,
                client_wa: &order.client_wa,
                major: &order.major,
                institution_name: &order.institution_name,
                report_type: order.report_type,
                package_type: order.package_type,
                deadline_at: &order.deadline_at,
                raw_notes: &order.raw_notes,
                guideline_text: &order.guideline_text,
                raw_docx_extracted_text: &order.raw_docx_extracted_text,
                photo_filenames: &photo_filenames,
                has_raw_docx: order.files.iter().any(|f| f.file_kind == "raw_docx"),
                has_guideline_file: order.files.iter().any(|f| f.file_kind == "guideline"),
            });
            for item in live_g.missing_materials {
                push_unique_candidate(
                    &mut candidates,
                    &mut keys,
                    item,
                    "live_check",
                    "Cek Bahan Awal".to_string(),
                    None,
                );
            }
        }
    }

    let mut unresolved_items = Vec::new();
    let mut resolved_items = Vec::new();
    let mut has_rev_source = false;
    let mut has_cur_source = false;
    let mut max_origin_rev: Option<i64> = checked_revision_number;

    for cand in candidates {
        if cand.source_kind.starts_with("revision_") {
            has_rev_source = true;
        } else {
            has_cur_source = true;
        }
        let origin_revision = cand.origin_rev.map(|r| r.revision_number);
        if let Some(rn) = origin_revision {
            max_origin_rev = Some(max_origin_rev.map_or(rn, |cur| cur.max(rn)));
        }

        let added_delta = match cand.origin_rev {
            Some(rev) => {
                let d_notes = compute_added_text_delta(&order.raw_notes, &rev.raw_notes_snapshot);
                let d_guide =
                    compute_added_text_delta(&order.guideline_text, &rev.guideline_text_snapshot);
                let d_docx = compute_added_text_delta(
                    &order.raw_docx_extracted_text,
                    &rev.raw_docx_extracted_text_snapshot,
                );
                [d_notes, d_guide, d_docx]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            None => String::new(),
        };

        let resolved_reason =
            evaluate_missing_item_resolution(&cand.label, order, cand.origin_rev, &added_delta);
        let resolved = resolved_reason.is_some();

        let dto = FollowupMissingItemDto {
            id: stable_missing_item_id(&cand.label),
            label: cand.label,
            source_kind: cand.source_kind.to_string(),
            source_label: cand.source_label,
            origin_revision,
            resolved,
            resolved_reason,
        };
        if resolved {
            resolved_items.push(dto);
        } else {
            unresolved_items.push(dto);
        }
    }

    let pending_count = unresolved_items.len();
    let resolved_count = resolved_items.len();
    let source_mode = if has_rev_source && has_cur_source {
        "mixed"
    } else if has_rev_source || checked_revision_number.is_some() {
        "revision_log"
    } else if pending_count + resolved_count > 0 {
        "current"
    } else {
        "none"
    };

    let wa_rev_context = if matches!(source_mode, "revision_log" | "mixed") {
        max_origin_rev
    } else {
        None
    };
    let unresolved_labels: Vec<String> = unresolved_items.iter().map(|i| i.label.clone()).collect();
    let wa_followup_text = compose_post_deal_followup_wa(
        &order.client_name,
        &order.order_code,
        order.report_type,
        &unresolved_labels,
        wa_rev_context,
    );

    let mut items = unresolved_items;
    items.extend(resolved_items);

    FollowupMissingSummaryDto {
        source_mode: source_mode.to_string(),
        source_revision_number: max_origin_rev,
        pending_count,
        resolved_count,
        items,
        wa_followup_text,
    }
}

pub fn wa_draft_claims_complete(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "udah lengkap",
        "sudah lengkap",
        "bahan utama lengkap",
        "semua bahan lengkap",
        "semua data lengkap",
        "data udah lengkap",
        "data sudah lengkap",
        "tidak ada bahan yang kurang",
        "nggak ada yang kurang",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
}

fn format_missing_bullets(items: &[String]) -> String {
    format_grouped_missing_items(items).0
}

pub fn compose_confirmation_checklist_wa(
    client_name: &str,
    order_code: &str,
    items: &[String],
    stage_label: &str,
) -> Option<String> {
    let cleaned = merge_missing_items(items, &[]);
    if cleaned.is_empty() {
        return None;
    }
    let (list, count) = format_grouped_missing_items(&cleaned);
    if count == 0 {
        return None;
    }
    Some(format!(
        "Halo kak {client_name}! 👋\n\nUpdate order {order_code} ({stage_label}) — supaya dokumennya rapi tanpa bagian kosong, boleh bantu konfirmasi *{count} poin* berikut ya kak:\n\n{list}\n\nBoleh balas langsung di chat ini (sebutkan nomornya atau kirim bertahap) ya kak, nanti langsung kita masukkan ke dokumen! 🙏"
    ))
}

pub fn compose_wa_reply_draft_from_ctx(
    ctx: &WaDraftContext<'_>,
    guideline: &ExtractedGuideline,
    quote: &QuoteEstimate,
    extra_missing: &[String],
) -> String {
    let all_missing = merge_missing_items(&guideline.missing_materials, extra_missing);
    let margin_str = format!(
        "{}-{}-{}-{} cm",
        guideline.margin_cm.top,
        guideline.margin_cm.left,
        guideline.margin_cm.bottom,
        guideline.margin_cm.right
    );
    let missing_block = if all_missing.is_empty() {
        "Semua bahan utama udah lengkap nih, siap langsung kita gas susun outline!".to_string()
    } else {
        format!(
            "Biar hasilnya makin presisi & nggak ada bagian yang masih kosong, boleh bantu kirim/konfirmasi data berikut ya:\n\n{}",
            format_missing_bullets(&all_missing)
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
        ctx.client_name,
        ctx.order_code,
        ctx.report_type.label(),
        ctx.package_type.label(),
        guideline.paper_size,
        margin_str,
        guideline.font_family,
        guideline.font_size,
        guideline.line_spacing,
        guideline.roman_sections.join(", "),
        ctx.package_type.label(),
        quote.estimated_pages,
        quote.urgency_level,
        format_idr_plain(quote.total_price_idr),
        missing_block
    )
}

#[allow(dead_code)]
fn compose_wa_reply_draft(
    input: &OrderAgentInput<'_>,
    guideline: &ExtractedGuideline,
    quote: &QuoteEstimate,
) -> String {
    let ctx = WaDraftContext {
        order_code: input.order_code,
        client_name: input.client_name,
        report_type: input.report_type,
        package_type: input.package_type,
    };
    compose_wa_reply_draft_from_ctx(&ctx, guideline, quote, &[])
}

pub fn reconcile_wa_reply_draft(
    raw_draft: Option<&str>,
    ctx: &WaDraftContext<'_>,
    guideline: Option<&ExtractedGuideline>,
    quote: Option<&QuoteEstimate>,
    extra_missing: &[String],
) -> String {
    let primary_missing = guideline
        .map(|g| g.missing_materials.as_slice())
        .unwrap_or(&[]);
    let all_missing = merge_missing_items(primary_missing, extra_missing);

    let cleaned = raw_draft
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sanitize_forbidden_word);

    let Some(draft) = cleaned else {
        if let (Some(g), Some(q)) = (guideline, quote) {
            return compose_wa_reply_draft_from_ctx(ctx, g, q, extra_missing);
        }
        return compose_confirmation_checklist_wa(
            ctx.client_name,
            ctx.order_code,
            &all_missing,
            "Konfirmasi Data",
        )
        .unwrap_or_default();
    };

    if all_missing.is_empty() {
        return draft;
    }

    if wa_draft_claims_complete(&draft) {
        if let (Some(g), Some(q)) = (guideline, quote) {
            return compose_wa_reply_draft_from_ctx(ctx, g, q, extra_missing);
        }
        let filtered_lines: Vec<&str> = draft
            .lines()
            .filter(|line| !wa_draft_claims_complete(line))
            .collect();
        let base = filtered_lines.join("\n").trim().to_string();
        let block = format!(
            "Biar hasilnya makin presisi & nggak ada bagian yang masih kosong, boleh bantu kirim/konfirmasi data berikut ya:\n\n{}",
            format_missing_bullets(&all_missing)
        );
        return if base.is_empty() {
            block
        } else {
            format!("{base}\n\n{block}")
        };
    }

    // Regenerate auto-composed template cleanly when extra items arrive so bullets stay tidy.
    if let (Some(g), Some(q)) = (guideline, quote) {
        if draft.contains("Makasih udah order di diformat.id") {
            return compose_wa_reply_draft_from_ctx(ctx, g, q, extra_missing);
        }
    }

    let draft_norm = normalize_item_key(&draft);
    let uncovered: Vec<String> = all_missing
        .into_iter()
        .filter(|item| {
            let raw_core = core_item_text(item);
            let core_key = normalize_item_key(raw_core);
            let human_key = normalize_item_key(&humanize_client_item_text(raw_core));
            let has_raw = if core_key.len() >= 10 {
                draft_norm.contains(&core_key)
            } else {
                draft_norm.contains(&normalize_item_key(item))
            };
            let has_human = human_key.len() >= 10 && draft_norm.contains(&human_key);
            !has_raw && !has_human
        })
        .collect();

    if uncovered.is_empty() {
        draft
    } else {
        format!(
            "{draft}\n\nData tambahan yang masih perlu dikonfirmasi sebelum lanjut:\n\n{}",
            format_missing_bullets(&uncovered)
        )
    }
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
        let mut meta_lines = String::new();
        if !input.major.trim().is_empty() {
            meta_lines.push_str(&format!("\nJurusan/Prodi: {}", input.major.trim()));
        }
        if !input.institution_name.trim().is_empty() {
            meta_lines.push_str(&format!("\nInstansi: {}", input.institution_name.trim()));
        }
        let usr = format!(
            "Jenis: {}{}\nRoman sections: {:?}\nRequired chapters: {:?}\nCatatan klien:\n{}\nTeks docx mentah:\n{}\nFoto: {:?}",
            input.report_type.label(),
            meta_lines,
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

    let combined_notes =
        format!("{}\n{}", input.raw_notes, input.raw_docx_extracted_text).to_lowercase();
    let has_supervisor = has_any_keyword(&combined_notes, &["pembimbing", "dosen", "kepala"]);
    let has_supervisor_id = has_any_keyword(&combined_notes, &["nip", "nuptk", "nidn"]);
    let has_pengesahan_date = has_any_keyword(&combined_notes, &["tanggal pengesahan", "disahkan"]);
    let has_photo_caption = has_any_keyword(
        &combined_notes,
        &["caption", "keterangan foto", "gambar 1", "foto 1"],
    );

    let mut chapters = Vec::new();
    for (idx, sec) in guideline.roman_sections.iter().enumerate() {
        let sec_lower = sec.to_lowercase();
        let mut needs = Vec::new();
        if sec_lower.contains("pengesahan") {
            if !(has_supervisor && has_supervisor_id) {
                needs.push("Nama & NIP/NUPTK pembimbing / kepala program".to_string());
            }
            if !has_pengesahan_date {
                needs.push("Tanggal pengesahan laporan".to_string());
            }
        } else if sec_lower.contains("kata pengantar") && !combined_notes.contains("terima kasih") {
            needs.push("Pihak-pihak yang ingin disebutkan pada ucapan terima kasih".to_string());
        }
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
            let mut needs_bg = Vec::new();
            if !combined_notes.contains("tujuan") {
                needs_bg.push(
                    "Tujuan resmi dari sekolah/kampus atau instansi jika belum tercantum"
                        .to_string(),
                );
            }
            (
                vec![
                    OutlineSubsection {
                        title: "1.1 Latar Belakang".to_string(),
                        bullet_points: vec![
                            format!("Konteks pelaksanaan kegiatan {}", input.report_type.label()),
                            "Alasan pemilihan lokasi/topik berdasarkan catatan klien".to_string(),
                        ],
                        needs_confirmation_items: needs_bg,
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
            let needs_prof =
                if has_any_keyword(&combined_notes, &["alamat", "struktur", "visi", "profil"]) {
                    Vec::new()
                } else {
                    vec!["Alamat lengkap, struktur organisasi, dan profil resmi lokasi".to_string()]
                };
            (
                vec![OutlineSubsection {
                    title: format!("{}.1 Profil / Gambaran Umum", idx + 1),
                    bullet_points: vec![
                        "Sejarah singkat, visi-misi, dan struktur organisasi/lokasi".to_string(),
                    ],
                    needs_confirmation_items: needs_prof,
                }],
                false,
            )
        } else if upper.contains("ANGGARAN") {
            let needs_budget = if has_any_keyword(
                &combined_notes,
                &[
                    "anggaran",
                    "rp ",
                    "biaya",
                    "pengeluaran",
                    "pemasukan",
                    "nota",
                ],
            ) {
                Vec::new()
            } else {
                vec!["Rincian nominal & bukti nota transaksi yang belum dilampirkan".to_string()]
            };
            (
                vec![OutlineSubsection {
                    title: format!("{}.1 Rekapitulasi Pemasukan & Pengeluaran", idx + 1),
                    bullet_points: vec!["Tabel realisasi anggaran berbasis nota klien".to_string()],
                    needs_confirmation_items: needs_budget,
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
            if !input.photo_filenames.is_empty() && !has_photo_caption {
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
        let mut meta_lines = String::new();
        if !input.major.trim().is_empty() {
            meta_lines.push_str(&format!("\nJurusan/Prodi: {}", input.major.trim()));
        }
        if !input.institution_name.trim().is_empty() {
            meta_lines.push_str(&format!("\nInstansi: {}", input.institution_name.trim()));
        }
        let usr = format!(
            "Panduan: {}{}\nOutline:\n{}\nCatatan asli klien:\n{}\nTeks docx mentah:\n{}\nFoto: {:?}",
            serde_json::to_string(guideline).unwrap_or_default(),
            meta_lines,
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
    institution_name: &str,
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
        scrub_pii_with_institution(raw_notes, client_name, client_wa, institution_name);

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
        let (out, c, r) =
            scrub_pii_with_institution(&cleaned, client_name, client_wa, institution_name);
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
    tags = tags
        .iter()
        .map(|t| scrub_field(t, &mut categories, &mut replacements))
        .filter(|t| {
            let tl = t.to_lowercase();
            !tl.contains("[klien]")
                && !tl.contains("[kontak]")
                && !tl.contains("[email]")
                && !tl.contains("[id_disamarkan]")
                && !tl.contains("[sekolah]")
                && !tl.contains("[kampus]")
                && !tl.contains("[instansi]")
                && !tl.contains("[lokasi]")
        })
        .collect();

    if !order_code.trim().is_empty() {
        let scrub_code = |s: &str, reps: &mut usize| -> String {
            let (out, n) = replace_case_insensitive(s, order_code.trim(), "[ORDER]");
            *reps += n;
            out
        };
        title = scrub_code(&title, &mut replacements);
        hook = scrub_code(&hook, &mut replacements);
        angle = scrub_code(&angle, &mut replacements);
        outline_points = outline_points
            .iter()
            .map(|p| scrub_code(p, &mut replacements))
            .collect();
        tags = tags
            .iter()
            .map(|t| scrub_code(t, &mut replacements))
            .filter(|t| !t.to_lowercase().contains("[order]"))
            .collect();
    }

    let combined_check = format!(
        "{title} {hook} {angle} {} {}",
        outline_points.join(" "),
        tags.join(" ")
    )
    .to_lowercase();
    let lower_name = client_name.trim().to_lowercase();
    let lower_inst = institution_name.trim().to_lowercase();
    if (!lower_name.is_empty() && lower_name.len() >= 3 && combined_check.contains(&lower_name))
        || (!lower_inst.is_empty() && lower_inst.len() >= 3 && combined_check.contains(&lower_inst))
        || (!client_wa.trim().is_empty() && combined_check.contains(client_wa.trim()))
        || (!order_code.trim().is_empty() && combined_check.contains(&order_code.to_lowercase()))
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

fn scrub_pii_with_institution(
    text: &str,
    client_name: &str,
    client_wa: &str,
    institution_name: &str,
) -> (String, Vec<String>, usize) {
    let (mut out, mut categories, mut count) = scrub_pii(text, client_name, client_wa);
    let trimmed_inst = institution_name.trim();
    if trimmed_inst.chars().count() >= 3 {
        let (next, n) = replace_case_insensitive(&out, trimmed_inst, "[INSTANSI]");
        if n > 0 {
            out = next;
            count += n;
            if !categories.iter().any(|c| c == "instansi") {
                categories.push("instansi".to_string());
            }
        }
    }
    (out, categories, count)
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

    // 1. Exact client name & significant tokens (>= 3 chars; word-bounded when short)
    let trimmed_name = client_name.trim();
    if !trimmed_name.is_empty() {
        let (next, n) = replace_case_insensitive(&out, trimmed_name, "[KLIEN]");
        if n > 0 {
            out = next;
            count += n;
            mark_cat("nama_klien");
        }
        for token in trimmed_name.split_whitespace() {
            if token.chars().count() >= 3 {
                let (next, n) = if token.chars().count() <= 4 {
                    replace_word_case_insensitive(&out, token, "[KLIEN]")
                } else {
                    replace_case_insensitive(&out, token, "[KLIEN]")
                };
                if n > 0 {
                    out = next;
                    count += n;
                    mark_cat("nama_klien");
                }
            }
        }
    }

    // 2. Client WA & digit-normalized phone (including space/hyphen separated)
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

    let (next_spaced, spaced_n) = scrub_spaced_phone_numbers(&out);
    if spaced_n > 0 {
        out = next_spaced;
        count += spaced_n;
        mark_cat("kontak_wa");
    }

    // 3. Institution / company prefixes line-segment scrubber (word-bounded)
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

fn scrub_spaced_phone_numbers(input: &str) -> (String, usize) {
    let mut result = String::with_capacity(input.len());
    let mut count = 0usize;
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let ch_start = i;
        let prev_ok = input[..ch_start]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        let starts_phone = prev_ok
            && (input[i..].starts_with("08")
                || input[i..].starts_with("+62")
                || input[i..].starts_with("628"));

        if starts_phone {
            let mut end = i;
            let mut digits = 0usize;
            for (rel, c) in input[i..].char_indices() {
                if c.is_ascii_digit() {
                    digits += 1;
                    end = i + rel + c.len_utf8();
                } else if c == '+' && rel == 0 {
                    end = i + rel + c.len_utf8();
                } else if matches!(c, ' ' | '-') {
                    // Only continue if followed eventually by another digit within the same phone span
                    let rest = &input[i + rel + c.len_utf8()..];
                    if rest.starts_with(|nc: char| nc.is_ascii_digit()) {
                        end = i + rel + c.len_utf8();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            if (9..=15).contains(&digits) && end > i {
                let after_ok = input[end..]
                    .chars()
                    .next()
                    .map(|c| !c.is_alphanumeric())
                    .unwrap_or(true);
                if after_ok {
                    result.push_str("[KONTAK]");
                    i = end;
                    count += 1;
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap();
        result.push(ch);
        i += ch.len_utf8();
    }

    (result, count)
}

/// Finds the byte span `(start, end)` of `needle` inside `haystack` using safe ASCII
/// case-insensitive comparison over `char_indices()` (never panics on Unicode like `İ`).
fn find_ascii_ci_span(
    haystack: &str,
    needle: &str,
    require_prefix_boundary: bool,
    require_suffix_boundary: bool,
) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let needle_chars: Vec<char> = needle.chars().collect();
    let h_indices: Vec<(usize, char)> = haystack.char_indices().collect();
    if h_indices.len() < needle_chars.len() {
        return None;
    }

    for idx in 0..=(h_indices.len() - needle_chars.len()) {
        if require_prefix_boundary && idx > 0 && h_indices[idx - 1].1.is_alphanumeric() {
            continue;
        }
        let mut matched = true;
        for (offset, nc) in needle_chars.iter().enumerate() {
            if !h_indices[idx + offset].1.eq_ignore_ascii_case(nc) {
                matched = false;
                break;
            }
        }
        if !matched {
            continue;
        }
        let start = h_indices[idx].0;
        let last_idx = idx + needle_chars.len() - 1;
        let end = h_indices[last_idx].0 + h_indices[last_idx].1.len_utf8();
        if require_suffix_boundary {
            let after_ok = haystack[end..]
                .chars()
                .next()
                .map(|c| !c.is_alphanumeric())
                .unwrap_or(true);
            if !after_ok {
                continue;
            }
        }
        return Some((start, end));
    }
    None
}

fn scrub_prefixed_entity(input: &str, prefix: &str, placeholder: &str) -> (String, usize) {
    let mut result = String::with_capacity(input.len());
    let mut remaining = input;
    let mut count = 0usize;

    while let Some((start, end)) = find_ascii_ci_span(remaining, prefix, true, false) {
        result.push_str(&remaining[..start]);
        let after = &remaining[end..];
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

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> (String, usize) {
    replace_ci_inner(haystack, needle, replacement, false)
}

fn replace_word_case_insensitive(
    haystack: &str,
    needle: &str,
    replacement: &str,
) -> (String, usize) {
    replace_ci_inner(haystack, needle, replacement, true)
}

fn replace_ci_inner(
    haystack: &str,
    needle: &str,
    replacement: &str,
    word_bounded: bool,
) -> (String, usize) {
    if needle.is_empty() {
        return (haystack.to_string(), 0);
    }
    let mut result = String::with_capacity(haystack.len());
    let mut remaining = haystack;
    let mut count = 0usize;

    while let Some((start, end)) = find_ascii_ci_span(remaining, needle, word_bounded, word_bounded)
    {
        result.push_str(&remaining[..start]);
        result.push_str(replacement);
        remaining = &remaining[end..];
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
            major: "Teknik Komputer",
            institution_name: "SMK Negeri 1 Contoh",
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

    #[test]
    fn test_calculate_quote_with_custom_pricing() {
        let deadline = (Utc::now() + chrono::Duration::hours(12)).to_rfc3339();
        let input = OrderAgentInput {
            order_code: "DF-PRICE",
            client_name: "Bima",
            client_wa: "081200002222",
            major: "Sistem Informasi",
            institution_name: "Universitas Contoh",
            report_type: ReportType::Pkl,
            package_type: PackageType::PaketLengkap,
            deadline_at: &deadline,
            raw_notes: "Catatan singkat kegiatan magang.",
            guideline_text: "",
            raw_docx_extracted_text: "",
            photo_filenames: &[],
            has_raw_docx: false,
            has_guideline_file: false,
        };
        let guideline = ExtractedGuideline {
            margin_cm: MarginCm {
                top: 4.0,
                left: 4.0,
                bottom: 3.0,
                right: 3.0,
            },
            paper_size: "A4".to_string(),
            font_family: "Times New Roman".to_string(),
            font_size: 12.0,
            line_spacing: 1.5,
            roman_sections: vec!["Kata Pengantar".to_string()],
            arabic_start_chapter: "BAB I".to_string(),
            required_chapters: (1..=6).map(|n| format!("BAB {n}")).collect(),
            missing_materials: vec![],
        };
        let cfg = OrderPricingConfig {
            paket_rapi_base_idr: 65_000,
            paket_lengkap_base_idr: 150_000,
            base_pages_included: 20,
            extra_page_step: 4,
            extra_page_fee_idr: 12_000,
            base_chapters_included: 5,
            extra_chapter_fee_idr: 8_000,
            express_max_hours: 24,
            express_multiplier: 0.40,
            priority_max_hours: 72,
            priority_multiplier: 0.20,
            rounding_unit_idr: 5_000,
        };
        // 6 chapters -> base_pages = 24, extra_page_tiers = ceil((24-20)/4) = 1 -> 12_000
        // extra_chapters = 6-5 = 1 -> 8_000 => complexity_fee = 20_000
        // subtotal = 150_000 + 20_000 = 170_000
        // express (12h <= 24h) -> 170_000 * 0.40 = 68_000 -> rounded to 5_000 = 70_000
        let quote = calculate_quote_with_config(&input, &guideline, &cfg);
        assert_eq!(quote.base_price_idr, 150_000);
        assert_eq!(quote.estimated_pages, 24);
        assert_eq!(quote.complexity_fee_idr, 20_000);
        assert_eq!(quote.urgency_level, "express");
        assert_eq!(quote.urgency_fee_idr, 70_000);
        assert_eq!(quote.total_price_idr, 240_000);
    }

    #[test]
    fn test_reconcile_wa_draft_replaces_false_complete_claim() {
        let g = ExtractedGuideline {
            margin_cm: MarginCm {
                top: 4.0,
                left: 4.0,
                bottom: 3.0,
                right: 3.0,
            },
            paper_size: "A4".to_string(),
            font_family: "Times New Roman".to_string(),
            font_size: 12.0,
            line_spacing: 1.5,
            roman_sections: vec!["Kata Pengantar".to_string(), "Daftar Isi".to_string()],
            arabic_start_chapter: "BAB I PENDAHULUAN".to_string(),
            required_chapters: vec!["BAB I PENDAHULUAN".to_string()],
            missing_materials: vec!["Nama & NIP pembimbing belum lengkap".to_string()],
        };
        let q = QuoteEstimate {
            base_price_idr: 120_000,
            estimated_pages: 15,
            urgency_level: "reguler".to_string(),
            urgency_multiplier: 0.0,
            urgency_fee_idr: 0,
            complexity_fee_idr: 0,
            total_price_idr: 120_000,
            breakdown: vec![],
            rationale: "Standar".to_string(),
        };
        let ctx = WaDraftContext {
            order_code: "DF-TEST-WA",
            client_name: "Dina",
            report_type: ReportType::Pkl,
            package_type: PackageType::PaketLengkap,
        };
        let bad_draft = "Halo kak Dina! Semua bahan utama udah lengkap nih, langsung kita gas!";
        let fixed = reconcile_wa_reply_draft(
            Some(bad_draft),
            &ctx,
            Some(&g),
            Some(&q),
            &["BAB II: Alamat resmi lokasi PKL belum ada".to_string()],
        );
        assert!(!fixed.to_lowercase().contains("udah lengkap"));
        assert!(fixed.contains("Nama & NIP pembimbing belum lengkap"));
        assert!(fixed.contains("Alamat resmi lokasi PKL belum ada"));
    }

    #[tokio::test]
    async fn test_guideline_and_outline_missing_consistency() {
        let cfg = Config {
            host: "127.0.0.1".to_string(),
            port: 8080,
            database_url: "sqlite::memory:".to_string(),
            jwt_secret: "unit-test-secret-at-least-32-chars-long".to_string(),
            jwt_ttl_hours: 24,
            admin_username: "admin".to_string(),
            admin_password: Some("pw".to_string()),
            cors_allowed_origins: vec!["http://localhost:5173".to_string()],
            storage_kind: crate::config::StorageKind::Local,
            local_storage_dir: "./data/uploads".to_string(),
            public_media_base_url: "https://cdn.diformat.id".to_string(),
            r2: None,
            max_slide_bytes: 1024 * 1024,
            max_slides_per_carousel: 20,
            max_body_bytes: 10 * 1024 * 1024,
            claim_lease_seconds: 900,
            llm_base_url: None,
            llm_api_key: None,
            llm_model: "gpt-4o-mini".to_string(),
            public_intake_rate_limit_per_hour: 20,
            meta_instagram: Default::default(),
            rate_limits: Default::default(),
            marketing_schedule: Default::default(),
            telegram: Default::default(),
        };

        let input = OrderAgentInput {
            order_code: "DF-CONS-1",
            client_name: "Raka",
            client_wa: "081233334444",
            major: "",
            institution_name: "",
            report_type: ReportType::Pkl,
            package_type: PackageType::PaketLengkap,
            deadline_at: "2099-01-01T00:00:00Z",
            raw_notes: "Laporan PKL dengan pembimbing Pak Budi NIP 19800101. \
                        Profil instansi dan alamat lengkap Jl. Merdeka No. 10. \
                        Tujuan kegiatan sudah tercantum, terima kasih kepada semua pihak. \
                        Tanggal pengesahan 20 Desember 2026.",
            guideline_text: "A4 margin 4-4-3-3 Times New Roman 12pt spasi 1.5",
            raw_docx_extracted_text: "",
            photo_filenames: &[],
            has_raw_docx: false,
            has_guideline_file: true,
        };
        let g = extract_guideline_deterministic(&input);
        assert!(!g
            .missing_materials
            .iter()
            .any(|m| m.to_lowercase().contains("pembimbing")));
        assert!(!g
            .missing_materials
            .iter()
            .any(|m| m.to_lowercase().contains("profil")));

        let outline = run_agent2_outline(&cfg, &input, &g).await;
        let outline_missing = collect_outline_confirmation_items(&outline);
        assert!(
            outline_missing.is_empty(),
            "Expected no false outline confirmation items, got: {outline_missing:?}"
        );
    }

    #[test]
    fn test_compose_confirmation_checklist_wa_formatting() {
        assert!(compose_confirmation_checklist_wa("Raka", "DF-1", &[], "Outline BAB").is_none());
        let msg = compose_confirmation_checklist_wa(
            "Raka",
            "DF-1",
            &[
                "Halaman Pengesahan: NIP pembimbing".to_string(),
                "BAB II: Alamat instansi".to_string(),
            ],
            "Outline BAB",
        )
        .expect("should format non-empty checklist");
        assert!(msg.contains("DF-1"));
        assert!(msg.contains("*2 poin*"));
        assert!(msg.contains("*Halaman Pengesahan*"));
        assert!(msg.contains("1. NIP pembimbing"));
        assert!(msg.contains("*BAB II*"));
        assert!(msg.contains("2. Alamat instansi"));
    }

    #[test]
    fn test_followup_wa_no_truncation_grouped_and_humanized() {
        let mut items = vec![
            "Halaman Sampul (Cover): {{tahun_ajaran}} — tahun pelajaran laporan PKL".to_string(),
            "Halaman Sampul (Cover): Konfirmasi ukuran kertas final seluruh dokumen: template bagian S1–S5 memakai A4 sedangkan S6–S13 memakai Letter".to_string(),
            "Kata Pengantar: {{wali_kelas}} — nama Wali Kelas sesuai {{kelas}}".to_string(),
            "2.1 Sejarah Pendirian Perusahaan: {{narasi.sejarah_pendirian_perusahaan}} — narasi sejarah pendirian perusahaan tempat PKL".to_string(),
            "2.1.1 Visi, Misi, Motto, dan Logo Perusahaan: {{foto.logo_perusahaan}} — berkas gambar logo perusahaan untuk Gambar 0.1".to_string(),
            "Lembar Pengesahan Laporan di Tempat PKL: {{HRD_perusahaan}}".to_string(),
        ];
        for i in 7..=25 {
            items.push(format!(
                "BAB III Pembahasan: data kegiatan ke-{i} untuk lampiran"
            ));
        }

        let msg =
            compose_post_deal_followup_wa("Liana", "DF-270102-7PWS", ReportType::Pkl, &items, None)
                .expect("should build follow-up WA message");

        assert!(
            !msg.contains("poin lainnya"),
            "must not truncate items: {msg}"
        );
        assert!(msg.contains("*25 data*"), "expected 25 data count: {msg}");
        assert!(msg.contains("25. "), "expected item 25 present: {msg}");
        assert!(!msg.contains("{{"), "must strip raw template braces: {msg}");
        assert!(!msg.contains("}}"), "must strip raw template braces: {msg}");
        assert!(
            msg.contains("*Halaman Sampul (Cover)*"),
            "missing Cover section: {msg}"
        );
        assert!(
            msg.contains("1. Tahun pelajaran laporan PKL"),
            "missing humanized item 1: {msg}"
        );
        assert!(
            msg.contains("2. Konfirmasi ukuran kertas final seluruh dokumen: template bagian S1–S5 memakai A4 sedangkan S6–S13 memakai Letter"),
            "colon inside detail must stay under Cover section: {msg}"
        );
        assert!(
            msg.contains("Nama Wali Kelas sesuai kelas"),
            "inline placeholder should humanize: {msg}"
        );
        assert!(
            msg.contains("Narasi sejarah pendirian perusahaan tempat PKL"),
            "narasi prefix placeholder should become clean description: {msg}"
        );
        assert!(
            msg.contains("Berkas gambar logo perusahaan untuk Gambar 0.1"),
            "foto placeholder should become clean description: {msg}"
        );
        assert!(
            msg.contains("HRD perusahaan"),
            "standalone placeholder should humanize cleanly: {msg}"
        );
    }

    #[test]
    fn test_scrub_pii_unicode_and_pt_and_spaced_phone() {
        let input = "İstanbul campus PT Maju Jaya, font 12pt spasi 1.5, hubungi 0812 3456 7890 ya.";
        let (scrubbed, _, _) = scrub_pii(input, "Ali İstanbul", "081234567890");
        assert!(
            scrubbed.contains("12pt spasi 1.5"),
            "Must not corrupt '12pt ' into '[INSTANSI]': {scrubbed}"
        );
        assert!(
            !scrubbed.contains("0812 3456 7890"),
            "Must scrub spaced phone number: {scrubbed}"
        );
        assert!(
            scrubbed.contains("[NO_TELP]")
                || scrubbed.contains("[WA]")
                || !scrubbed.contains("3456"),
            "Phone digits should be scrubbed: {scrubbed}"
        );
        assert!(!scrubbed.contains("PT Maju Jaya"));
    }

    #[test]
    fn test_parse_margins_spaced_and_false_positives() {
        let m =
            parse_margins("margin 4 - 4 - 3 - 3 cm").expect("should parse spaced hyphen margins");
        assert_eq!(m.top, 4.0);
        assert_eq!(m.left, 4.0);
        assert_eq!(m.bottom, 3.0);
        assert_eq!(m.right, 3.0);

        let false_pos = parse_margins("topik 2 / batas 5 halaman minimal");
        assert!(
            false_pos.is_none(),
            "Must not treat 'topik 2 / batas 5' as margin spec: {false_pos:?}"
        );
    }

    fn sample_order_dto() -> OrderDto {
        OrderDto {
            id: "ord-1".to_string(),
            order_code: "DF-261231-TEST".to_string(),
            client_name: "Siti".to_string(),
            client_wa: "081234567890".to_string(),
            major: String::new(),
            institution_name: String::new(),
            report_type: ReportType::Pkl,
            package_type: PackageType::PaketLengkap,
            deadline_at: "2027-01-10T00:00:00Z".to_string(),
            status: OrderStatus::Drafting,
            raw_notes: "Kegiatan PKL di bengkel otomotif selama satu bulan.".to_string(),
            guideline_text: "A4 margin 4-4-3-3 Times New Roman 12pt spasi 1.5".to_string(),
            raw_docx_extracted_text: String::new(),
            extracted_guideline: None,
            quote_estimate: None,
            wa_reply_draft: Some("Estimasi biaya Rp 100.000 balas GAS".to_string()),
            outline: None,
            draft_sections: None,
            generated_docx_filename: Some("Laporan_PKL.docx".to_string()),
            generated_docx_size_bytes: Some(1024),
            qa_report: None,
            flywheel_idea_id: None,
            created_by: "admin".to_string(),
            created_at: "2026-12-30T00:00:00Z".to_string(),
            updated_at: "2026-12-31T00:00:00Z".to_string(),
            completed_at: None,
            files: Vec::new(),
        }
    }

    fn sample_revision(
        rev_num: i64,
        trigger: &str,
        raw_notes_snapshot: &str,
        markers: Vec<QaIssue>,
        draft_sections: Option<Vec<DraftChapter>>,
    ) -> OrderRevisionDto {
        OrderRevisionDto {
            id: format!("rev-{rev_num}"),
            order_id: "ord-1".to_string(),
            revision_number: rev_num,
            trigger_event: trigger.to_string(),
            status_at_snapshot: OrderStatus::QaReview,
            note: None,
            raw_notes_snapshot: raw_notes_snapshot.to_string(),
            guideline_text_snapshot: "A4 margin 4-4-3-3 Times New Roman 12pt spasi 1.5".to_string(),
            raw_docx_extracted_text_snapshot: String::new(),
            client_files: Vec::new(),
            draft_sections,
            generated_docx_filename: Some(format!("Laporan_v{rev_num}.docx")),
            generated_docx_size_bytes: Some(1024),
            qa_report: Some(QaReport {
                score: 80,
                passed: true,
                typos: Vec::new(),
                term_consistency: Vec::new(),
                chapter_completeness: Vec::new(),
                confirmation_markers: markers,
                checklist: Vec::new(),
                summary: format!("QA Rev #{rev_num}"),
            }),
            qa_preview_files: Vec::new(),
            created_by: "agent:qa-reviewer".to_string(),
            created_at: "2026-12-30T10:00:00Z".to_string(),
        }
    }

    #[test]
    fn test_followup_missing_pulls_from_previous_revision_log_when_qa_cleared() {
        let order = sample_order_dto();
        let rev1 = sample_revision(
            1,
            "qa_completed",
            &order.raw_notes,
            vec![
                QaIssue {
                    location: "BAB I".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Tanggal mulai PKL]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
                QaIssue {
                    location: "Halaman Pengesahan".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Nama & NIP pembimbing]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
                QaIssue {
                    location: "BAB II".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Alamat lengkap instansi]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
            ],
            None,
        );

        let summary = compute_order_followup_missing(&order, &[rev1]);
        assert_eq!(summary.source_mode, "revision_log");
        assert_eq!(summary.source_revision_number, Some(1));
        assert_eq!(summary.pending_count, 3);
        assert_eq!(summary.resolved_count, 0);
        assert!(summary.items.iter().all(|i| i.origin_revision == Some(1)));

        let wa = summary
            .wa_followup_text
            .expect("should generate post-deal WA follow-up");
        assert!(wa.contains("Rev #1"));
        assert!(wa.contains("Tanggal mulai PKL"));
        assert!(wa.contains("Nama & NIP pembimbing"));
        assert!(wa.contains("Alamat lengkap instansi"));
        assert!(!wa.contains("Estimasi biaya"));
        assert!(!wa.contains("GAS"));
        assert!(!wa.contains("Rp "));
    }

    #[test]
    fn test_followup_missing_dynamically_resolves_as_data_and_files_are_filled() {
        let mut order = sample_order_dto();
        let initial_notes = order.raw_notes.clone();
        order.files.push(crate::models::OrderFileDto {
            id: "f-photo".to_string(),
            order_id: "ord-1".to_string(),
            file_kind: "photo".to_string(),
            storage_key: "orders/ord-1/photo.png".to_string(),
            url: "https://example.com/photo.png".to_string(),
            filename: "kegiatan.png".to_string(),
            mime_type: "image/png".to_string(),
            size_bytes: 512,
            created_at: "2026-12-31T00:00:00Z".to_string(),
        });
        order.raw_notes = format!(
            "{initial_notes}\nTanggal mulai PKL: 12 Januari 2026.\nPembimbing: Pak Budi, NIP 198001012005011001.\nJumlah peserta: 75 orang."
        );

        let rev1 = sample_revision(
            1,
            "qa_completed",
            &initial_notes,
            vec![
                QaIssue {
                    location: "Lampiran".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Foto dokumentasi kegiatan]".to_string(),
                    suggestion: "Upload foto".to_string(),
                },
                QaIssue {
                    location: "BAB I".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Tanggal mulai PKL]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
                QaIssue {
                    location: "Halaman Pengesahan".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Nama & NIP pembimbing]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
                QaIssue {
                    location: "BAB III".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Jumlah peserta]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
                QaIssue {
                    location: "BAB II".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Alamat lengkap instansi]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
            ],
            None,
        );

        let summary = compute_order_followup_missing(&order, &[rev1]);
        assert_eq!(summary.pending_count, 1, "items: {:?}", summary.items);
        assert_eq!(summary.resolved_count, 4, "items: {:?}", summary.items);

        let resolved_items: Vec<_> = summary.items.iter().filter(|i| i.resolved).collect();
        assert!(resolved_items
            .iter()
            .all(|i| i.resolved_reason.as_deref().is_some_and(|r| !r.is_empty())));

        let pending = &summary.items[0];
        assert!(!pending.resolved);
        assert!(pending.label.contains("Alamat lengkap instansi"));

        let wa = summary.wa_followup_text.expect("still 1 pending item");
        assert!(wa.contains("Alamat lengkap instansi"));
        assert!(!wa.contains("Foto dokumentasi kegiatan"));
        assert!(!wa.contains("Tanggal mulai PKL"));
        assert!(!wa.contains("Nama & NIP pembimbing"));
        assert!(!wa.contains("Jumlah peserta"));
    }

    #[test]
    fn test_followup_missing_does_not_resurrect_old_rev1_markers_after_clean_rev2_qa() {
        let order = sample_order_dto();
        let rev2_clean = sample_revision(2, "qa_completed", &order.raw_notes, Vec::new(), None);
        let rev1_dirty = sample_revision(
            1,
            "qa_completed",
            &order.raw_notes,
            vec![
                QaIssue {
                    location: "BAB I".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Tanggal mulai PKL]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
                QaIssue {
                    location: "BAB II".to_string(),
                    issue: "[PERLU KONFIRMASI KLIEN: Alamat lengkap instansi]".to_string(),
                    suggestion: "Lengkapi".to_string(),
                },
            ],
            None,
        );

        // revisions are ordered newest-first (revision_number DESC)
        let summary = compute_order_followup_missing(&order, &[rev2_clean, rev1_dirty]);
        assert_eq!(summary.source_revision_number, Some(2));
        assert_eq!(summary.pending_count, 0);
        assert_eq!(summary.resolved_count, 0);
        assert!(summary.wa_followup_text.is_none());
    }
}
