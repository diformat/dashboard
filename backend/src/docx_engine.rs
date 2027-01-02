use std::io::{Cursor, Read, Write};

use flate2::read::ZlibDecoder;
use quick_xml::{events::Event, Reader};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use crate::{
    error::AppError,
    models::{DraftChapter, ExtractedGuideline, ReportType},
};

pub fn cm_to_twips(cm: f64) -> u32 {
    (cm.clamp(0.5, 10.0) * 566.929).round() as u32
}

fn paper_size_twips(paper: &str) -> (u32, u32) {
    match paper.trim().to_uppercase().as_str() {
        "LETTER" => (12240, 15840),
        "F4" | "FOLIO" => (12190, 18711),
        _ => (11906, 16838), // A4
    }
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        // Strip disallowed XML 1.0 control chars (allow tab \x09, LF \x0A, CR \x0D).
        if (code <= 0x08) || code == 0x0B || code == 0x0C || (0x0E..=0x1F).contains(&code) {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

const MAX_DOCX_XML_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PDF_STREAM_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PDF_TOTAL_BYTES: usize = 8 * 1024 * 1024;

/// Extracts readable paragraph text from a `.docx` ZIP archive (`word/document.xml`).
pub fn extract_text_from_docx(bytes: &[u8]) -> Result<String, AppError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| AppError::BadRequest(format!("Invalid .docx archive: {e}")))?;

    let mut xml_content = String::new();
    {
        let doc_file = archive
            .by_name("word/document.xml")
            .map_err(|_| AppError::BadRequest("Missing word/document.xml in .docx".to_string()))?;
        let mut limited = doc_file.take(MAX_DOCX_XML_BYTES + 1);
        limited
            .read_to_string(&mut xml_content)
            .map_err(|e| AppError::BadRequest(format!("Failed reading word/document.xml: {e}")))?;
        if xml_content.len() as u64 > MAX_DOCX_XML_BYTES {
            return Err(AppError::BadRequest(
                "word/document.xml exceeds maximum allowed extracted size (4 MB)".to_string(),
            ));
        }
    }

    let mut reader = Reader::from_str(&xml_content);
    reader.config_mut().trim_text(false);

    let mut paragraphs: Vec<String> = Vec::new();
    let mut current_para = String::new();
    let mut in_text = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"t" => in_text = true,
                b"p" => current_para.clear(),
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"tab" => {
                    if !current_para.is_empty() {
                        current_para.push('\t');
                    }
                }
                b"br" => current_para.push('\n'),
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if in_text {
                    if let Ok(decoded) = t.unescape() {
                        current_para.push_str(&decoded);
                    }
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"t" => in_text = false,
                b"p" => {
                    let trimmed = current_para.trim();
                    if !trimmed.is_empty() {
                        paragraphs.push(trimmed.to_string());
                    }
                    current_para.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(AppError::BadRequest(format!(
                    "Malformed XML inside .docx: {err}"
                )));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(paragraphs.join("\n"))
}

/// Best-effort text extractor for uploaded `.docx`, `.txt`, `.md`, or simple `.pdf`.
pub fn extract_text_from_upload(bytes: &[u8], filename: &str, mime: &str) -> String {
    let lower_name = filename.to_lowercase();
    let lower_mime = mime.to_lowercase();

    if lower_name.ends_with(".docx") || lower_mime.contains("wordprocessingml.document") {
        return extract_text_from_docx(bytes).unwrap_or_default();
    }

    if lower_name.ends_with(".txt")
        || lower_name.ends_with(".md")
        || lower_mime.starts_with("text/")
    {
        return String::from_utf8_lossy(bytes).trim().to_string();
    }

    if lower_name.ends_with(".pdf") || lower_mime.contains("pdf") {
        return extract_text_from_pdf_best_effort(bytes);
    }

    String::new()
}

fn extract_text_from_pdf_best_effort(bytes: &[u8]) -> String {
    let mut chunks: Vec<String> = Vec::new();
    // Extract literal strings from raw PDF bytes
    collect_pdf_tj_strings(bytes, &mut chunks);

    // Attempt to inflate FlateDecode streams with strict decompression caps
    let stream_marker = b"stream";
    let end_marker = b"endstream";
    let mut pos = 0;
    let mut total_decompressed = 0usize;
    while let Some(rel) = find_subslice(&bytes[pos..], stream_marker) {
        let mut start = pos + rel + stream_marker.len();
        if bytes.get(start) == Some(&b'\r') && bytes.get(start + 1) == Some(&b'\n') {
            start += 2;
        } else if bytes.get(start) == Some(&b'\n') {
            start += 1;
        }
        if let Some(end_rel) = find_subslice(&bytes[start..], end_marker) {
            let stream_data = bytes[start..start + end_rel].trim_ascii_end();
            let decoder = ZlibDecoder::new(stream_data);
            let mut limited = decoder.take(MAX_PDF_STREAM_BYTES + 1);
            let mut decompressed = Vec::new();
            if limited.read_to_end(&mut decompressed).is_ok()
                && (decompressed.len() as u64) <= MAX_PDF_STREAM_BYTES
            {
                total_decompressed = total_decompressed.saturating_add(decompressed.len());
                if total_decompressed > MAX_PDF_TOTAL_BYTES {
                    break;
                }
                collect_pdf_tj_strings(&decompressed, &mut chunks);
            }
            pos = start + end_rel + end_marker.len();
        } else {
            break;
        }
        if chunks.len() > 4000 {
            break;
        }
    }

    let joined = chunks.join(" ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn collect_pdf_tj_strings(data: &[u8], out: &mut Vec<String>) {
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'(' {
            i += 1;
            let mut s = String::new();
            let mut escaped = false;
            while i < data.len() {
                let b = data[i];
                if escaped {
                    match b {
                        b'n' => s.push('\n'),
                        b'r' => s.push(' '),
                        b't' => s.push(' '),
                        _ => {
                            if b.is_ascii_graphic() || b == b' ' {
                                s.push(b as char);
                            }
                        }
                    }
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b')' {
                    break;
                } else if b.is_ascii_graphic() || b == b' ' {
                    s.push(b as char);
                }
                i += 1;
            }
            let cleaned = s.trim();
            if cleaned.len() >= 2 && cleaned.chars().any(|c| c.is_ascii_alphabetic()) {
                out.push(cleaned.to_string());
            }
        }
        i += 1;
    }
}

/// Renders a formatted OOXML `.docx` archive with exact cm->twips margins,
/// native Word `Heading1`/`Heading2` styles, automatic TOC field, and Section Breaks
/// separating Roman (`i, ii, iii`) front matter from Arabic (`1, 2, 3`) chapters.
pub fn build_formatted_docx(
    title: &str,
    report_type: ReportType,
    client_name: &str,
    major: &str,
    institution_name: &str,
    guideline: &ExtractedGuideline,
    sections: &[DraftChapter],
) -> Result<Vec<u8>, AppError> {
    let (pg_w, pg_h) = paper_size_twips(&guideline.paper_size);
    let mar_top = cm_to_twips(guideline.margin_cm.top);
    let mar_left = cm_to_twips(guideline.margin_cm.left);
    let mar_bottom = cm_to_twips(guideline.margin_cm.bottom);
    let mar_right = cm_to_twips(guideline.margin_cm.right);

    let font_family = if guideline.font_family.trim().is_empty() {
        "Times New Roman"
    } else {
        guideline.font_family.trim()
    };
    let font_half_pt = ((guideline.font_size.clamp(9.0, 16.0)) * 2.0).round() as u32;
    let line_twips = ((guideline.line_spacing.clamp(1.0, 2.5)) * 240.0).round() as u32;

    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
  <Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>
  <Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>
  <Override PartName="/word/footer2.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let doc_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rIdSettings" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>
  <Relationship Id="rIdFooterRoman" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>
  <Relationship Id="rIdFooterArabic" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer2.xml"/>
</Relationships>"#;

    let settings_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:updateFields w:val="true"/>
</w:settings>"#;

    let font_esc = xml_escape(font_family);
    let h1_sz = font_half_pt + 4;
    let h2_sz = font_half_pt;
    let styles_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}" w:cs="{font_esc}"/>
        <w:sz w:val="{font_half_pt}"/>
        <w:szCs w:val="{font_half_pt}"/>
      </w:rPr>
    </w:rPrDefault>
    <w:pPrDefault>
      <w:pPr>
        <w:spacing w:line="{line_twips}" w:lineRule="auto" w:after="120"/>
      </w:pPr>
    </w:pPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:jc w:val="both"/>
      <w:spacing w:line="{line_twips}" w:lineRule="auto" w:after="120"/>
    </w:pPr>
    <w:rPr>
      <w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}" w:cs="{font_esc}"/>
      <w:sz w:val="{font_half_pt}"/>
      <w:szCs w:val="{font_half_pt}"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:jc w:val="center"/>
      <w:spacing w:before="120" w:after="240" w:line="{line_twips}" w:lineRule="auto"/>
      <w:outlineLvl w:val="0"/>
    </w:pPr>
    <w:rPr>
      <w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}" w:cs="{font_esc}"/>
      <w:b/>
      <w:sz w:val="{h1_sz}"/>
      <w:szCs w:val="{h1_sz}"/>
      <w:color w:val="0F172A"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading2">
    <w:name w:val="heading 2"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:jc w:val="left"/>
      <w:spacing w:before="180" w:after="100" w:line="{line_twips}" w:lineRule="auto"/>
      <w:outlineLvl w:val="1"/>
    </w:pPr>
    <w:rPr>
      <w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}" w:cs="{font_esc}"/>
      <w:b/>
      <w:sz w:val="{h2_sz}"/>
      <w:szCs w:val="{h2_sz}"/>
      <w:color w:val="0F172A"/>
    </w:rPr>
  </w:style>
</w:styles>"#
    );

    let footer_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p>
    <w:pPr><w:jc w:val="center"/></w:pPr>
    <w:r>
      <w:rPr><w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}"/><w:sz w:val="20"/></w:rPr>
    </w:r>
    <w:fldSimple w:instr=" PAGE ">
      <w:r>
        <w:rPr><w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}"/><w:sz w:val="20"/></w:rPr>
        <w:t>1</w:t>
      </w:r>
    </w:fldSimple>
  </w:p>
</w:ftr>"#
    );

    let mut body = String::new();

    // Cover page (inside Roman section 1)
    let report_label = match report_type {
        ReportType::Pkl => "LAPORAN PRAKTIK KERJA LAPANGAN (PKL)",
        ReportType::Kkn => "LAPORAN KULIAH KERJA NYATA (KKN)",
        ReportType::Lpj => "LAPORAN PERTANGGUNGJAWABAN (LPJ)",
        ReportType::Lainnya => "LAPORAN RESMI",
    };
    body.push_str(&centered_bold_para(report_label, font_half_pt + 6, 360));
    body.push_str(&centered_bold_para(
        &title.to_uppercase(),
        font_half_pt + 8,
        720,
    ));
    body.push_str(&centered_para(
        &format!("Disusun oleh: {client_name}"),
        font_half_pt,
        if !major.trim().is_empty() || !institution_name.trim().is_empty() {
            120
        } else {
            240
        },
    ));
    if !major.trim().is_empty() {
        body.push_str(&centered_para(
            &format!("Jurusan / Program Studi: {}", major.trim()),
            font_half_pt,
            if !institution_name.trim().is_empty() {
                120
            } else {
                240
            },
        ));
    }
    if !institution_name.trim().is_empty() {
        body.push_str(&centered_bold_para(
            &institution_name.trim().to_uppercase(),
            font_half_pt + 2,
            240,
        ));
    }
    let cover_marker = if !institution_name.trim().is_empty() {
        "[PERLU KONFIRMASI KLIEN: NIM/NIS, Logo Instansi, Tahun Akademik]"
    } else {
        "[PERLU KONFIRMASI KLIEN: NIM/NIS, Logo & Nama Sekolah/Kampus, Tahun Akademik]"
    };
    body.push_str(&centered_para(cover_marker, font_half_pt, 1400));
    body.push_str(&centered_para(
        "Diformat dengan standar diformat.id",
        20,
        240,
    ));

    let roman_chapters: Vec<&DraftChapter> = sections
        .iter()
        .filter(|s| s.numbering_type.eq_ignore_ascii_case("roman"))
        .collect();
    let arabic_chapters: Vec<&DraftChapter> = sections
        .iter()
        .filter(|s| !s.numbering_type.eq_ignore_ascii_case("roman"))
        .collect();

    // Section 1: Roman Front Matter
    for ch in &roman_chapters {
        body.push_str(page_break_para());
        body.push_str(&heading1_para(&ch.title));
        if ch.title.to_lowercase().contains("daftar isi") {
            body.push_str(&toc_field_block(&arabic_chapters, font_esc.as_str()));
        } else {
            append_chapter_body(&mut body, ch);
        }
    }

    // Section Break closing Section 1 (lowerRoman starting at i)
    body.push_str(&format!(
        r#"<w:p><w:pPr><w:sectPr>
  <w:footerReference w:type="default" r:id="rIdFooterRoman"/>
  <w:pgSz w:w="{pg_w}" w:h="{pg_h}"/>
  <w:pgMar w:top="{mar_top}" w:right="{mar_right}" w:bottom="{mar_bottom}" w:left="{mar_left}" w:header="708" w:footer="708" w:gutter="0"/>
  <w:pgNumType w:fmt="lowerRoman" w:start="1"/>
</w:sectPr></w:pPr></w:p>"#
    ));

    // Section 2: Arabic Main Chapters starting at 1
    for (idx, ch) in arabic_chapters.iter().enumerate() {
        if idx > 0 {
            body.push_str(page_break_para());
        }
        let full_title = if ch.title.to_uppercase().starts_with("BAB")
            || ch.title.to_uppercase().contains("DAFTAR PUSTAKA")
            || ch.title.to_uppercase().contains("LAMPIRAN")
        {
            ch.title.clone()
        } else {
            format!(
                "BAB {} {}",
                to_roman_upper(ch.number.max(1)),
                ch.title.to_uppercase()
            )
        };
        body.push_str(&heading1_para(&full_title));
        append_chapter_body(&mut body, ch);
    }

    // Final body sectPr for Section 2 (decimal starting at 1)
    body.push_str(&format!(
        r#"<w:sectPr>
  <w:footerReference w:type="default" r:id="rIdFooterArabic"/>
  <w:pgSz w:w="{pg_w}" w:h="{pg_h}"/>
  <w:pgMar w:top="{mar_top}" w:right="{mar_right}" w:bottom="{mar_bottom}" w:left="{mar_left}" w:header="708" w:footer="708" w:gutter="0"/>
  <w:pgNumType w:fmt="decimal" w:start="1"/>
</w:sectPr>"#
    ));

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    {body}
  </w:body>
</w:document>"#
    );

    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        for (path, content) in [
            ("[Content_Types].xml", content_types),
            ("_rels/.rels", root_rels),
            ("word/_rels/document.xml.rels", doc_rels),
            ("word/settings.xml", settings_xml),
            ("word/styles.xml", styles_xml.as_str()),
            ("word/footer1.xml", footer_xml.as_str()),
            ("word/footer2.xml", footer_xml.as_str()),
            ("word/document.xml", document_xml.as_str()),
        ] {
            zip.start_file(path, opts)
                .map_err(|e| AppError::Internal(format!("DOCX zip start_file failed: {e}")))?;
            zip.write_all(content.as_bytes())
                .map_err(|e| AppError::Internal(format!("DOCX zip write failed: {e}")))?;
        }

        zip.finish()
            .map_err(|e| AppError::Internal(format!("DOCX zip finish failed: {e}")))?;
    }

    Ok(buffer.into_inner())
}

fn append_chapter_body(body: &mut String, ch: &DraftChapter) {
    for sub in &ch.subsections {
        if !sub.title.trim().is_empty() {
            body.push_str(&heading2_para(&sub.title));
        }
        for p in &sub.paragraphs {
            if !p.trim().is_empty() {
                body.push_str(&normal_para_with_highlights(p));
            }
        }
    }
}

fn page_break_para() -> &'static str {
    r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#
}

fn heading1_para(text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        xml_escape(text)
    )
}

fn heading2_para(text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        xml_escape(text)
    )
}

fn centered_bold_para(text: &str, half_pt: u32, after_twips: u32) -> String {
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/><w:spacing w:after="{after_twips}"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="{half_pt}"/><w:szCs w:val="{half_pt}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        xml_escape(text)
    )
}

fn centered_para(text: &str, half_pt: u32, after_twips: u32) -> String {
    if text.contains("[PERLU KONFIRMASI KLIEN") {
        return format!(
            r#"<w:p><w:pPr><w:jc w:val="center"/><w:spacing w:after="{after_twips}"/></w:pPr><w:r><w:rPr><w:highlight w:val="yellow"/><w:sz w:val="{half_pt}"/><w:szCs w:val="{half_pt}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            xml_escape(text)
        );
    }
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/><w:spacing w:after="{after_twips}"/></w:pPr><w:r><w:rPr><w:sz w:val="{half_pt}"/><w:szCs w:val="{half_pt}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        xml_escape(text)
    )
}

/// Renders a normal paragraph and highlights any `[PERLU KONFIRMASI KLIEN...]` segments in yellow.
fn normal_para_with_highlights(text: &str) -> String {
    let mut runs = String::new();
    let marker = "[PERLU KONFIRMASI KLIEN";
    let mut rest = text;

    while let Some(start) = rest.find(marker) {
        let before = &rest[..start];
        if !before.is_empty() {
            runs.push_str(&format!(
                r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#,
                xml_escape(before)
            ));
        }
        let after_start = &rest[start..];
        let end = after_start
            .find(']')
            .map(|i| i + 1)
            .unwrap_or(after_start.len());
        let flagged = &after_start[..end];
        runs.push_str(&format!(
            r#"<w:r><w:rPr><w:highlight w:val="yellow"/><w:b/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
            xml_escape(flagged)
        ));
        rest = &after_start[end..];
    }

    if !rest.is_empty() {
        runs.push_str(&format!(
            r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#,
            xml_escape(rest)
        ));
    }

    format!(r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr>{runs}</w:p>"#)
}

fn toc_field_block(arabic_chapters: &[&DraftChapter], font_esc: &str) -> String {
    let mut out = String::new();
    out.push_str(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#,
    );
    out.push_str(&format!(
        r#"<w:p><w:r><w:rPr><w:i/><w:color w:val="64748B"/><w:rFonts w:ascii="{font_esc}" w:hAnsi="{font_esc}"/></w:rPr><w:t xml:space="preserve">(Klik kanan → Update Field di Microsoft Word untuk memperbarui nomor halaman otomatis)</w:t></w:r></w:p>"#
    ));
    for ch in arabic_chapters {
        out.push_str(&format!(
            r#"<w:p><w:r><w:b/><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            xml_escape(&ch.title)
        ));
        for sub in &ch.subsections {
            if !sub.title.trim().is_empty() {
                out.push_str(&format!(
                    r#"<w:p><w:pPr><w:ind w:left="360"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                    xml_escape(&sub.title)
                ));
            }
        }
    }
    out.push_str(r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#);
    out
}

pub fn to_roman_upper(num: usize) -> String {
    match num {
        1 => "I".to_string(),
        2 => "II".to_string(),
        3 => "III".to_string(),
        4 => "IV".to_string(),
        5 => "V".to_string(),
        6 => "VI".to_string(),
        7 => "VII".to_string(),
        8 => "VIII".to_string(),
        9 => "IX".to_string(),
        10 => "X".to_string(),
        n => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DraftSubsection, MarginCm};

    #[test]
    fn test_cm_to_twips_standard_4433() {
        assert_eq!(cm_to_twips(4.0), 2268);
        assert_eq!(cm_to_twips(3.0), 1701);
        assert_eq!(cm_to_twips(2.5), 1417);
    }

    #[test]
    fn test_build_and_extract_docx_roundtrip() {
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
            roman_sections: vec!["Kata Pengantar".to_string(), "Daftar Isi".to_string()],
            arabic_start_chapter: "BAB I PENDAHULUAN".to_string(),
            required_chapters: vec!["BAB I PENDAHULUAN".to_string()],
            missing_materials: vec![],
        };

        let sections = vec![
            DraftChapter {
                number: 1,
                title: "Kata Pengantar".to_string(),
                numbering_type: "roman".to_string(),
                subsections: vec![DraftSubsection {
                    title: String::new(),
                    paragraphs: vec!["Puji syukur ke hadirat Tuhan Yang Maha Esa.".to_string()],
                }],
            },
            DraftChapter {
                number: 2,
                title: "Daftar Isi".to_string(),
                numbering_type: "roman".to_string(),
                subsections: vec![],
            },
            DraftChapter {
                number: 1,
                title: "BAB I PENDAHULUAN".to_string(),
                numbering_type: "arabic".to_string(),
                subsections: vec![DraftSubsection {
                    title: "1.1 Latar Belakang".to_string(),
                    paragraphs: vec![
                        "Praktik kerja dilakukan di unit administrasi. [PERLU KONFIRMASI KLIEN: tanggal mulai dan selesai]".to_string(),
                    ],
                }],
            },
        ];

        let bytes = build_formatted_docx(
            "Laporan PKL Administrasi",
            ReportType::Pkl,
            "Budi Santoso",
            "Teknik Informatika",
            "Politeknik Negeri Contoh",
            &guideline,
            &sections,
        )
        .unwrap();

        // Inspect archive XML entries
        let mut archive = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut doc_xml = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut doc_xml)
            .unwrap();
        assert!(doc_xml.contains("w:top=\"2268\""));
        assert!(doc_xml.contains("w:left=\"2268\""));
        assert!(doc_xml.contains("w:bottom=\"1701\""));
        assert!(doc_xml.contains("w:right=\"1701\""));
        assert!(doc_xml.contains("w:fmt=\"lowerRoman\""));
        assert!(doc_xml.contains("w:fmt=\"decimal\""));
        assert!(doc_xml.contains("TOC \\o \"1-3\""));
        assert!(doc_xml.contains("w:val=\"yellow\""));

        let mut styles_xml = String::new();
        archive
            .by_name("word/styles.xml")
            .unwrap()
            .read_to_string(&mut styles_xml)
            .unwrap();
        assert!(styles_xml.contains("w:styleId=\"Heading1\""));
        assert!(styles_xml.contains("w:styleId=\"Heading2\""));
        assert!(styles_xml.contains("w:outlineLvl w:val=\"0\""));
        assert!(styles_xml.contains("w:outlineLvl w:val=\"1\""));

        let extracted = extract_text_from_docx(&bytes).unwrap();
        assert!(extracted.contains("BAB I PENDAHULUAN"));
        assert!(extracted.contains("1.1 Latar Belakang"));
        assert!(extracted.contains("PERLU KONFIRMASI KLIEN"));
    }

    #[test]
    fn test_xml_escape_strips_control_chars() {
        let escaped = xml_escape("A\x00B\x0CC\tD\nE\rF <tag> & \"q\"");
        assert!(!escaped.contains('\x00'));
        assert!(!escaped.contains('\x0C'));
        assert!(escaped.contains("ABC\tD\nE\rF &lt;tag&gt; &amp; &quot;q&quot;"));
    }
}
