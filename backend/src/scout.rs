use std::{net::IpAddr, time::Duration};

use reqwest::{redirect::Policy, Client};
use serde::Deserialize;
use tokio::net::lookup_host;
use url::Url;

use crate::{
    config::Config,
    error::AppError,
    llm,
    models::{CompanyProfileDto, ScoutSourceDto},
};

pub const SCOUT_NOTES_START: &str = "--- [DATA PERUSAHAAN · DIVISI SCOUT] ---";
pub const SCOUT_NOTES_END: &str = "--- [/DATA PERUSAHAAN · DIVISI SCOUT] ---";
const MAX_FETCH_BYTES: usize = 512 * 1024;
const MAX_REDIRECT_HOPS: usize = 3;
const MAX_PAGE_TEXT_CHARS: usize = 12_000;
const USER_AGENT: &str = "diformat-scout/1.0 (+https://diformat.id)";

#[derive(Debug, Clone, Default)]
pub struct ExtractedPage {
    pub title: Option<String>,
    pub meta_description: Option<String>,
    pub json_ld_profiles: Vec<CompanyProfileDto>,
    pub subpage_links: Vec<String>,
    pub clean_text: String,
}

#[derive(Debug, Clone)]
pub struct BuiltInScrapeOutcome {
    pub profile: CompanyProfileDto,
    pub summary: String,
    pub sources: Vec<ScoutSourceDto>,
    pub raw_excerpt: String,
    pub scrape_method: String,
    pub llm_used: bool,
}

fn is_public_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
    let is_benchmark = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    let is_doc = (o[0] == 192 && o[1] == 0 && o[2] == 2)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113);
    !(v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || is_cgnat
        || is_benchmark
        || is_doc)
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return false;
            }
            let seg0 = v6.segments()[0];
            !((seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80)
        }
    }
}

pub fn validate_public_http_url(raw_url: &str) -> Result<Url, AppError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest("URL tidak boleh kosong".to_string()));
    }
    let url = Url::parse(trimmed)
        .map_err(|_| AppError::BadRequest(format!("Format URL tidak valid: '{trimmed}'")))?;

    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::BadRequest(format!(
            "Skema URL '{}' tidak diizinkan (hanya http/https).",
            url.scheme()
        )));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::BadRequest(
            "URL tidak boleh mengandung kredensial user:pass.".to_string(),
        ));
    }

    let host = url
        .host_str()
        .ok_or_else(|| AppError::BadRequest("URL tidak memiliki host.".to_string()))?;
    let lower = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower.is_empty()
        || lower == "localhost"
        || lower == "metadata.google.internal"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return Err(AppError::BadRequest(format!(
            "Host '{host}' diblokir demi keamanan SSRF."
        )));
    }

    if let Ok(ip) = lower
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        if !is_public_ip(ip) {
            return Err(AppError::BadRequest(format!(
                "Alamat IP '{ip}' bukan IP publik dan diblokir demi keamanan SSRF."
            )));
        }
        return Ok(url);
    }

    if !lower.contains('.') {
        return Err(AppError::BadRequest(format!(
            "Host '{host}' harus berupa domain publik yang valid."
        )));
    }

    Ok(url)
}

pub fn normalize_company_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest("URL tidak boleh kosong".to_string()));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = validate_public_http_url(&with_scheme)?;
    Ok(parsed.to_string())
}

async fn verify_host_public_dns(url: &Url) -> Result<(), AppError> {
    let Some(host) = url.host_str() else {
        return Err(AppError::BadRequest("URL tidak memiliki host.".to_string()));
    };
    let port = url.port_or_known_default().unwrap_or(443);
    let trimmed_host = host.trim_start_matches('[').trim_end_matches(']');

    if let Ok(ip) = trimmed_host.parse::<IpAddr>() {
        if !is_public_ip(ip) {
            return Err(AppError::BadRequest(format!(
                "Alamat IP '{ip}' diblokir demi keamanan SSRF."
            )));
        }
        return Ok(());
    }

    let addrs = lookup_host((trimmed_host, port))
        .await
        .map_err(|e| AppError::BadGateway(format!("Gagal resolve DNS untuk '{host}': {e}")))?;

    let mut seen_any = false;
    for sock in addrs {
        seen_any = true;
        if !is_public_ip(sock.ip()) {
            return Err(AppError::BadRequest(format!(
                "Domain '{host}' mengarah ke IP non-publik ({}) dan diblokir.",
                sock.ip()
            )));
        }
    }
    if !seen_any {
        return Err(AppError::BadGateway(format!(
            "Tidak ditemukan alamat IP untuk domain '{host}'."
        )));
    }
    Ok(())
}

async fn fetch_public_text_capped(
    client: &Client,
    raw_url: &str,
    max_bytes: usize,
) -> Result<(String, String), AppError> {
    let mut current_url = validate_public_http_url(raw_url)?;

    for hop in 0..=MAX_REDIRECT_HOPS {
        verify_host_public_dns(&current_url).await?;

        let mut resp = client
            .get(current_url.clone())
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml,application/json,text/plain;q=0.9,*/*;q=0.1",
            )
            .send()
            .await
            .map_err(|e| AppError::BadGateway(format!("Gagal mengakses '{}': {e}", current_url)))?;

        if resp.status().is_redirection() {
            if hop == MAX_REDIRECT_HOPS {
                return Err(AppError::BadGateway(format!(
                    "Terlalu banyak redirect saat mengakses '{raw_url}'."
                )));
            }
            let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Err(AppError::BadGateway(
                    "Respons redirect tanpa header Location.".to_string(),
                ));
            };
            let next_url = current_url
                .join(loc.trim())
                .map_err(|_| AppError::BadRequest(format!("Redirect URL tidak valid: '{loc}'")))?;
            current_url = validate_public_http_url(next_url.as_str())?;
            continue;
        }

        if !resp.status().is_success() {
            return Err(AppError::BadGateway(format!(
                "Server '{}' mengembalikan status HTTP {}.",
                current_url,
                resp.status().as_u16()
            )));
        }

        if let Some(ct) = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
        {
            let ct_low = ct.to_ascii_lowercase();
            let allowed = ct_low.contains("text/")
                || ct_low.contains("json")
                || ct_low.contains("xml")
                || ct_low.contains("xhtml");
            if !allowed {
                return Err(AppError::BadGateway(format!(
                    "Tipe konten '{}' pada '{}' bukan teks/HTML/JSON.",
                    ct, current_url
                )));
            }
        }

        let mut buf: Vec<u8> = Vec::with_capacity(8192);
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| AppError::BadGateway(format!("Gagal membaca respons: {e}")))?
        {
            let remaining = max_bytes.saturating_sub(buf.len());
            if remaining == 0 {
                break;
            }
            let take = chunk.len().min(remaining);
            buf.extend_from_slice(&chunk[..take]);
            if buf.len() >= max_bytes {
                break;
            }
        }

        let body = String::from_utf8_lossy(&buf).into_owned();
        return Ok((current_url.to_string(), body));
    }

    Err(AppError::BadGateway(
        "Gagal mengambil halaman publik.".to_string(),
    ))
}

fn find_ascii_ci_from(haystack: &str, needle_lower: &str, start: usize) -> Option<usize> {
    if start >= haystack.len() {
        return None;
    }
    let hb = &haystack.as_bytes()[start..];
    let nb = needle_lower.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return None;
    }
    hb.windows(nb.len())
        .position(|w| {
            w.iter()
                .zip(nb.iter())
                .all(|(h, n)| h.to_ascii_lowercase() == *n)
        })
        .map(|pos| start + pos)
}

fn decode_html_entities(input: &str) -> String {
    let out = input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&rdquo;", "\"")
        .replace("&ldquo;", "\"");

    // Decode simple numeric entities like &#8211;
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(amp) = rest.find("&#") {
        result.push_str(&rest[..amp]);
        let after = &rest[amp + 2..];
        if let Some(semi) = after.find(';') {
            if semi <= 8 {
                let code_str = &after[..semi];
                let parsed = if let Some(hex_str) = code_str
                    .strip_prefix('x')
                    .or_else(|| code_str.strip_prefix('X'))
                {
                    u32::from_str_radix(hex_str, 16).ok()
                } else {
                    code_str.parse::<u32>().ok()
                };
                if let Some(ch) = parsed.and_then(char::from_u32) {
                    result.push(ch);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        result.push_str("&#");
        rest = after;
    }
    result.push_str(rest);
    result
}

fn extract_attr_value(tag_inner: &str, attr_name: &str) -> Option<String> {
    let lower = tag_inner.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let mut search_from = 0;
    while let Some(pos) = lower[search_from..].find(&needle) {
        let abs = search_from + pos;
        let boundary_ok = abs == 0
            || tag_inner.as_bytes()[abs - 1].is_ascii_whitespace()
            || tag_inner.as_bytes()[abs - 1] == b'"'
            || tag_inner.as_bytes()[abs - 1] == b'\'';
        if !boundary_ok {
            search_from = abs + needle.len();
            continue;
        }
        let val_start = abs + needle.len();
        let after = tag_inner[val_start..].trim_start();
        if let Some(rest) = after.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                let val = decode_html_entities(rest[..end].trim());
                return if val.is_empty() { None } else { Some(val) };
            }
        } else if let Some(rest) = after.strip_prefix('\'') {
            if let Some(end) = rest.find('\'') {
                let val = decode_html_entities(rest[..end].trim());
                return if val.is_empty() { None } else { Some(val) };
            }
        } else {
            let end = after
                .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
                .unwrap_or(after.len());
            let val = decode_html_entities(after[..end].trim());
            return if val.is_empty() { None } else { Some(val) };
        }
        search_from = val_start;
    }
    None
}

fn parse_json_ld_object(val: &serde_json::Value, out: &mut Vec<CompanyProfileDto>) {
    match val {
        serde_json::Value::Array(arr) => {
            for item in arr {
                parse_json_ld_object(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(graph) = map.get("@graph") {
                parse_json_ld_object(graph, out);
            }
            let typ_match = match map.get("@type") {
                Some(serde_json::Value::String(s)) => is_org_schema_type(s),
                Some(serde_json::Value::Array(arr)) => arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .any(is_org_schema_type),
                _ => false,
            };
            if typ_match {
                let str_field = |k: &str| {
                    map.get(k)
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                };
                let (address, city) = match map.get("address") {
                    Some(serde_json::Value::String(s)) => {
                        let t = s.trim();
                        (
                            if t.is_empty() {
                                None
                            } else {
                                Some(t.to_string())
                            },
                            None,
                        )
                    }
                    Some(serde_json::Value::Object(addr)) => {
                        let s = |k: &str| {
                            addr.get(k)
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|v| !v.is_empty())
                        };
                        let locality = s("addressLocality");
                        let parts: Vec<&str> = [
                            s("streetAddress"),
                            locality,
                            s("addressRegion"),
                            s("postalCode"),
                            s("addressCountry"),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        let joined = if parts.is_empty() {
                            None
                        } else {
                            Some(parts.join(", "))
                        };
                        (joined, locality.map(str::to_string))
                    }
                    _ => (None, None),
                };

                if let Some(name) = str_field("name").or_else(|| str_field("legalName")) {
                    out.push(CompanyProfileDto {
                        official_name: name,
                        industry: str_field("industry"),
                        address,
                        city,
                        website: str_field("url"),
                        phone: str_field("telephone"),
                        email: str_field("email"),
                        founded_year: str_field("foundingDate"),
                        overview: str_field("description"),
                        ..Default::default()
                    });
                }
            }
        }
        _ => {}
    }
}

fn is_org_schema_type(t: &str) -> bool {
    let low = t.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "organization"
            | "corporation"
            | "localbusiness"
            | "educationalorganization"
            | "governmentorganization"
            | "ngo"
            | "collegeoruniversity"
            | "school"
            | "hospital"
            | "medicalclinic"
            | "hotel"
            | "store"
            | "automotivebusiness"
    )
}

fn remove_tag_blocks(html: &str, tag_lower: &str) -> String {
    let open_pat = format!("<{tag_lower}");
    let close_pat = format!("</{tag_lower}>");
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;

    while let Some(open_pos) = find_ascii_ci_from(html, &open_pat, cursor) {
        let next_ch = html.as_bytes().get(open_pos + open_pat.len()).copied();
        let valid_tag = matches!(
            next_ch,
            Some(b'>') | Some(b' ') | Some(b'\n') | Some(b'\t') | Some(b'\r') | Some(b'/')
        );
        if !valid_tag {
            let next_pos = open_pos + open_pat.len();
            out.push_str(&html[cursor..next_pos]);
            cursor = next_pos;
            continue;
        }
        out.push_str(&html[cursor..open_pos]);
        if let Some(close_pos) = find_ascii_ci_from(html, &close_pat, open_pos) {
            cursor = close_pos + close_pat.len();
        } else {
            cursor = html.len();
            break;
        }
    }
    if cursor < html.len() {
        out.push_str(&html[cursor..]);
    }
    out
}

fn remove_html_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(start) = html[cursor..].find("<!--") {
        let abs = cursor + start;
        out.push_str(&html[cursor..abs]);
        if let Some(end) = html[abs + 4..].find("-->") {
            cursor = abs + 4 + end + 3;
        } else {
            cursor = html.len();
            break;
        }
    }
    if cursor < html.len() {
        out.push_str(&html[cursor..]);
    }
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

pub fn extract_html_metadata_and_text(html: &str, base_url: Option<&Url>) -> ExtractedPage {
    let mut page = ExtractedPage::default();

    // 1. Extract <title>
    if let Some(t_start) = find_ascii_ci_from(html, "<title", 0) {
        if let Some(gt) = html[t_start..].find('>') {
            let content_start = t_start + gt + 1;
            if let Some(t_end) = find_ascii_ci_from(html, "</title>", content_start) {
                let raw_t = decode_html_entities(html[content_start..t_end].trim());
                let compact = raw_t.split_whitespace().collect::<Vec<_>>().join(" ");
                if !compact.is_empty() {
                    page.title = Some(truncate_chars(&compact, 160));
                }
            }
        }
    }

    // 2. Extract <meta description / og:description>
    let mut pos = 0;
    while let Some(m_start) = find_ascii_ci_from(html, "<meta", pos) {
        let Some(gt) = html[m_start..].find('>') else {
            break;
        };
        let tag_inner = &html[m_start + 5..m_start + gt];
        pos = m_start + gt + 1;

        let name = extract_attr_value(tag_inner, "name")
            .or_else(|| extract_attr_value(tag_inner, "property"))
            .map(|s| s.to_ascii_lowercase());
        if matches!(
            name.as_deref(),
            Some("description") | Some("og:description")
        ) {
            if let Some(content) = extract_attr_value(tag_inner, "content") {
                let compact = content.split_whitespace().collect::<Vec<_>>().join(" ");
                if !compact.is_empty()
                    && page
                        .meta_description
                        .as_deref()
                        .is_none_or(|cur| compact.len() > cur.len())
                {
                    page.meta_description = Some(truncate_chars(&compact, 500));
                }
            }
        }
    }

    // 3. Extract <script type="application/ld+json">
    let mut s_pos = 0;
    while let Some(start) = find_ascii_ci_from(html, "<script", s_pos) {
        let Some(gt) = html[start..].find('>') else {
            break;
        };
        let attrs = &html[start + 7..start + gt];
        let body_start = start + gt + 1;
        let Some(end) = find_ascii_ci_from(html, "</script>", body_start) else {
            break;
        };
        s_pos = end + 9;
        if attrs.to_ascii_lowercase().contains("ld+json") {
            let json_text = html[body_start..end].trim();
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(json_text) {
                parse_json_ld_object(&parsed, &mut page.json_ld_profiles);
            }
        }
    }

    // 4. Discover up to 2 relevant same-origin subpage links
    if let Some(base) = base_url {
        let keywords = [
            "tentang", "about", "profil", "profile", "visi", "misi", "kontak", "contact",
            "struktur",
        ];
        let mut a_pos = 0;
        while let Some(start) = find_ascii_ci_from(html, "<a", a_pos) {
            let next_b = html.as_bytes().get(start + 2).copied();
            if !matches!(next_b, Some(b' ') | Some(b'\n') | Some(b'\t') | Some(b'\r')) {
                a_pos = start + 2;
                continue;
            }
            let Some(gt) = html[start..].find('>') else {
                break;
            };
            let attrs = &html[start + 2..start + gt];
            a_pos = start + gt + 1;

            let Some(href) = extract_attr_value(attrs, "href") else {
                continue;
            };
            let href_low = href.to_ascii_lowercase();
            if !keywords.iter().any(|kw| href_low.contains(kw)) {
                continue;
            }
            if let Ok(resolved) = base.join(href.trim()) {
                if resolved.host_str() == base.host_str()
                    && matches!(resolved.scheme(), "http" | "https")
                    && resolved.as_str() != base.as_str()
                {
                    let mut clean = resolved;
                    clean.set_fragment(None);
                    let s = clean.to_string();
                    if !page.subpage_links.contains(&s) {
                        page.subpage_links.push(s);
                        if page.subpage_links.len() >= 2 {
                            break;
                        }
                    }
                }
            }
        }
    }

    // 5. Strip noisy tags & comments to produce clean readable text
    let mut cleaned = remove_html_comments(html);
    for tag in ["script", "style", "noscript", "svg", "iframe"] {
        cleaned = remove_tag_blocks(&cleaned, tag);
    }

    let mut text = String::with_capacity(cleaned.len() / 2);
    let mut in_tag = false;
    let mut tag_buf = String::new();
    for ch in cleaned.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let t = tag_buf
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(
                    t.as_str(),
                    "br" | "p"
                        | "div"
                        | "li"
                        | "tr"
                        | "td"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "section"
                        | "article"
                        | "footer"
                        | "header"
                ) {
                    text.push('\n');
                } else {
                    text.push(' ');
                }
                tag_buf.clear();
            } else if tag_buf.len() < 48 {
                tag_buf.push(ch);
            }
        } else if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else {
            text.push(ch);
        }
    }

    let decoded = decode_html_entities(&text);
    let lines: Vec<String> = decoded
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| l.len() >= 3)
        .collect();
    page.clean_text = truncate_chars(&lines.join("\n"), MAX_PAGE_TEXT_CHARS);

    page
}

#[derive(Debug, Deserialize)]
struct WikiSearchResponse {
    query: Option<WikiSearchQuery>,
}

#[derive(Debug, Deserialize)]
struct WikiSearchQuery {
    #[serde(default)]
    search: Vec<WikiSearchHit>,
}

#[derive(Debug, Deserialize)]
struct WikiSearchHit {
    title: String,
}

#[derive(Debug, Deserialize)]
struct WikiSummaryResponse {
    title: Option<String>,
    extract: Option<String>,
    content_urls: Option<WikiContentUrls>,
}

#[derive(Debug, Deserialize)]
struct WikiContentUrls {
    desktop: Option<WikiDesktopUrl>,
}

#[derive(Debug, Deserialize)]
struct WikiDesktopUrl {
    page: Option<String>,
}

fn urlencode_query(q: &str) -> String {
    url::form_urlencoded::byte_serialize(q.as_bytes()).collect()
}

fn is_social_or_directory_host(url_str: &str) -> bool {
    let Ok(u) = Url::parse(url_str) else {
        return true;
    };
    let Some(h) = u.host_str() else {
        return true;
    };
    let l = h.to_ascii_lowercase();
    [
        "instagram.com",
        "facebook.com",
        "tiktok.com",
        "youtube.com",
        "twitter.com",
        "x.com",
        "linkedin.com",
        "wikipedia.org",
        "google.com",
        "maps.google.com",
    ]
    .iter()
    .any(|d| l == *d || l.ends_with(&format!(".{d}")))
}

fn extract_duckduckgo_results(html: &str) -> Vec<ScoutSourceDto> {
    let mut results = Vec::new();
    let mut pos = 0;

    while let Some(a_start) = find_ascii_ci_from(html, "result__a", pos) {
        let tag_start = html[..a_start].rfind('<').unwrap_or(a_start);
        let Some(gt) = html[a_start..].find('>') else {
            break;
        };
        let attrs = &html[tag_start..a_start + gt];
        let text_start = a_start + gt + 1;
        let Some(a_end) = find_ascii_ci_from(html, "</a>", text_start) else {
            break;
        };
        pos = a_end + 4;

        let raw_href = extract_attr_value(attrs, "href").unwrap_or_default();
        let target_url = if let Some(uddg_pos) = raw_href.find("uddg=") {
            let encoded = &raw_href[uddg_pos + 5..];
            let end = encoded.find('&').unwrap_or(encoded.len());
            url::form_urlencoded::parse(format!("u={}", &encoded[..end]).as_bytes())
                .find(|(k, _)| k == "u")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default()
        } else {
            raw_href
        };

        if !target_url.starts_with("http://") && !target_url.starts_with("https://") {
            continue;
        }
        if validate_public_http_url(&target_url).is_err() {
            continue;
        }

        let title_raw = remove_tag_blocks(&html[text_start..a_end], "script");
        let title_clean = strip_inline_tags(&title_raw);
        let snippet = find_ascii_ci_from(html, "result__snippet", pos).and_then(|sn_start| {
            let sn_gt = html[sn_start..].find('>')?;
            let content_start = sn_start + sn_gt + 1;
            let content_end = find_ascii_ci_from(html, "</a>", content_start)
                .or_else(|| find_ascii_ci_from(html, "</div>", content_start))?;
            if content_start - pos > 1500 {
                return None;
            }
            let s = strip_inline_tags(&html[content_start..content_end]);
            if s.is_empty() {
                None
            } else {
                Some(truncate_chars(&s, 360))
            }
        });

        results.push(ScoutSourceDto {
            title: if title_clean.is_empty() {
                target_url.clone()
            } else {
                truncate_chars(&title_clean, 140)
            },
            url: target_url,
            snippet,
        });
        if results.len() >= 4 {
            break;
        }
    }
    results
}

fn strip_inline_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }
    decode_html_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

async fn discover_wikipedia_id(
    client: &Client,
    company_name: &str,
) -> Option<(ScoutSourceDto, String)> {
    let search_url = format!(
        "https://id.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=2&format=json",
        urlencode_query(company_name)
    );
    let (_, body) = fetch_public_text_capped(client, &search_url, 128 * 1024)
        .await
        .ok()?;
    let parsed: WikiSearchResponse = serde_json::from_str(&body).ok()?;
    let hit = parsed.query?.search.into_iter().next()?;

    let name_tokens: Vec<String> = company_name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 3 && !matches!(*t, "pt" | "cv" | "ud" | "pd" | "tbk" | "persero"))
        .map(str::to_string)
        .collect();
    let hit_lower = hit.title.to_lowercase();
    if !name_tokens.is_empty() && !name_tokens.iter().any(|t| hit_lower.contains(t.as_str())) {
        return None;
    }

    let slug = hit.title.replace(' ', "_");
    let summary_url = format!(
        "https://id.wikipedia.org/api/rest_v1/page/summary/{}",
        urlencode_query(&slug)
    );
    let (_, s_body) = fetch_public_text_capped(client, &summary_url, 128 * 1024)
        .await
        .ok()?;
    let sum: WikiSummaryResponse = serde_json::from_str(&s_body).ok()?;
    let extract = sum.extract?.trim().to_string();
    if extract.is_empty() {
        return None;
    }
    let page_url = sum
        .content_urls
        .and_then(|c| c.desktop)
        .and_then(|d| d.page)
        .unwrap_or_else(|| format!("https://id.wikipedia.org/wiki/{slug}"));
    let title = sum.title.unwrap_or(hit.title);

    Some((
        ScoutSourceDto {
            title: format!("Wikipedia ID: {title}"),
            url: page_url,
            snippet: Some(truncate_chars(&extract, 320)),
        },
        extract,
    ))
}

fn find_line_matching(text: &str, needles: &[&str]) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.len() < 8 || trimmed.len() > 260 {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if needles.iter().any(|n| lower.contains(n)) {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn find_email_in_text(text: &str) -> Option<String> {
    for word in text.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'' | '<' | '>' | '(' | ')')
    }) {
        let cleaned = word.trim_matches('.').trim_matches(':');
        if let Some((local, dom)) = cleaned.split_once('@') {
            if !local.is_empty()
                && dom.contains('.')
                && !dom.starts_with('.')
                && !dom.ends_with('.')
                && cleaned.len() <= 100
                && !cleaned.contains("example.com")
            {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

fn find_phone_in_text(text: &str) -> Option<String> {
    for line in text.lines() {
        let lower = line.to_lowercase();
        if !(lower.contains("telp")
            || lower.contains("telepon")
            || lower.contains("phone")
            || lower.contains("kontak")
            || lower.contains("+62")
            || lower.contains("(02"))
        {
            continue;
        }
        let mut digits_buf = String::new();
        for ch in line.chars() {
            if ch.is_ascii_digit() || matches!(ch, '+' | '-' | ' ' | '(' | ')') {
                digits_buf.push(ch);
            } else {
                let d_count = digits_buf.chars().filter(|c| c.is_ascii_digit()).count();
                if (8..=15).contains(&d_count) {
                    return Some(digits_buf.trim().to_string());
                }
                digits_buf.clear();
            }
        }
        let d_count = digits_buf.chars().filter(|c| c.is_ascii_digit()).count();
        if (8..=15).contains(&d_count) {
            return Some(digits_buf.trim().to_string());
        }
    }
    None
}

fn merge_profile_defaults(base: &mut CompanyProfileDto, fallback: &CompanyProfileDto) {
    if base.official_name.trim().is_empty() {
        base.official_name = fallback.official_name.clone();
    }
    if base.industry.is_none() {
        base.industry = fallback.industry.clone();
    }
    if base.address.is_none() {
        base.address = fallback.address.clone();
    }
    if base.city.is_none() {
        base.city = fallback.city.clone();
    }
    if base.website.is_none() {
        base.website = fallback.website.clone();
    }
    if base.phone.is_none() {
        base.phone = fallback.phone.clone();
    }
    if base.email.is_none() {
        base.email = fallback.email.clone();
    }
    if base.founded_year.is_none() {
        base.founded_year = fallback.founded_year.clone();
    }
    if base.overview.is_none() {
        base.overview = fallback.overview.clone();
    }
    if base.vision.is_none() {
        base.vision = fallback.vision.clone();
    }
    if base.mission.is_empty() {
        base.mission = fallback.mission.clone();
    }
    if base.products_services.is_empty() {
        base.products_services = fallback.products_services.clone();
    }
    if base.org_structure.is_none() {
        base.org_structure = fallback.org_structure.clone();
    }
    if base.operating_hours.is_none() {
        base.operating_hours = fallback.operating_hours.clone();
    }
    if base.additional_facts.is_empty() {
        base.additional_facts = fallback.additional_facts.clone();
    }
}

pub fn auto_summary_from_profile(profile: &CompanyProfileDto, sources_count: usize) -> String {
    let mut parts = Vec::new();
    if let Some(ref ind) = profile.industry {
        parts.push(ind.clone());
    }
    if let Some(ref city) = profile.city {
        parts.push(city.clone());
    } else if let Some(ref addr) = profile.address {
        parts.push(truncate_chars(addr, 80));
    }
    if parts.is_empty() {
        if let Some(ref ov) = profile.overview {
            return truncate_chars(ov, 180);
        }
        format!(
            "Profil {} berhasil dikumpulkan dari {} sumber.",
            profile.official_name, sources_count
        )
    } else {
        format!(
            "{} — {} ({} sumber).",
            profile.official_name,
            parts.join(" · "),
            sources_count
        )
    }
}

pub async fn execute_builtin_company_scrape(
    config: &Config,
    company_name: &str,
    company_url: Option<&str>,
    location_hint: Option<&str>,
    focus_fields: &[String],
) -> Result<BuiltInScrapeOutcome, AppError> {
    let client = Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| AppError::Internal(format!("Gagal membuat HTTP client Scout: {e}")))?;

    let mut sources: Vec<ScoutSourceDto> = Vec::new();
    let mut text_chunks: Vec<String> = Vec::new();
    let mut deterministic = CompanyProfileDto {
        official_name: company_name.trim().to_string(),
        city: location_hint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        ..Default::default()
    };
    let mut methods: Vec<&'static str> = Vec::new();
    let mut fetched_official_url: Option<String> = None;

    // 1. Direct URL fetch (if provided)
    if let Some(raw_url) = company_url.map(str::trim).filter(|s| !s.is_empty()) {
        let normalized = normalize_company_url(raw_url)?;
        if let Ok((final_url, html)) =
            fetch_public_text_capped(&client, &normalized, MAX_FETCH_BYTES).await
        {
            let parsed_url = Url::parse(&final_url).ok();
            let page = extract_html_metadata_and_text(&html, parsed_url.as_ref());
            fetched_official_url = Some(final_url.clone());
            deterministic.website = Some(final_url.clone());
            methods.push("website_fetch");

            for ld in &page.json_ld_profiles {
                merge_profile_defaults(&mut deterministic, ld);
            }
            if deterministic.overview.is_none() {
                deterministic.overview = page.meta_description.clone();
            }
            sources.push(ScoutSourceDto {
                title: page
                    .title
                    .clone()
                    .unwrap_or_else(|| company_name.to_string()),
                url: final_url,
                snippet: page.meta_description.clone(),
            });
            if !page.clean_text.is_empty() {
                text_chunks.push(format!("[Website Utama]\n{}", page.clean_text));
            }

            // Follow up to 2 about/contact subpages on same origin
            for sub_url in page.subpage_links.into_iter().take(2) {
                if let Ok((sf_url, s_html)) =
                    fetch_public_text_capped(&client, &sub_url, MAX_FETCH_BYTES).await
                {
                    let sub_page = extract_html_metadata_and_text(&s_html, None);
                    for ld in &sub_page.json_ld_profiles {
                        merge_profile_defaults(&mut deterministic, ld);
                    }
                    sources.push(ScoutSourceDto {
                        title: sub_page.title.unwrap_or_else(|| sf_url.clone()),
                        url: sf_url,
                        snippet: sub_page.meta_description,
                    });
                    if !sub_page.clean_text.is_empty() {
                        text_chunks.push(format!(
                            "[Halaman Pendukung]\n{}",
                            truncate_chars(&sub_page.clean_text, 4000)
                        ));
                    }
                }
            }
        }
    }

    // 2. Wikipedia ID discovery (when official site not provided or text still sparse)
    let combined_len: usize = text_chunks.iter().map(|s| s.len()).sum();
    if company_url.is_none() || combined_len < 600 {
        if let Some((wiki_src, wiki_extract)) = discover_wikipedia_id(&client, company_name).await {
            methods.push("wikipedia_id");
            if deterministic.overview.is_none() {
                deterministic.overview = Some(truncate_chars(&wiki_extract, 600));
            }
            sources.push(wiki_src);
            text_chunks.push(format!("[Wikipedia Bahasa Indonesia]\n{wiki_extract}"));
        }
    }

    // 3. DuckDuckGo HTML Lite discovery
    if company_url.is_none() || text_chunks.is_empty() {
        let query_str = match location_hint.map(str::trim).filter(|s| !s.is_empty()) {
            Some(loc) => format!("{company_name} {loc} profil alamat resmi"),
            None => format!("{company_name} profil alamat resmi"),
        };
        let ddg_url = format!(
            "https://html.duckduckgo.com/html/?q={}",
            urlencode_query(&query_str)
        );
        if let Ok((_, ddg_html)) =
            fetch_public_text_capped(&client, &ddg_url, MAX_FETCH_BYTES).await
        {
            let ddg_hits = extract_duckduckgo_results(&ddg_html);
            if !ddg_hits.is_empty() {
                methods.push("duckduckgo_search");
                let candidate_site = ddg_hits
                    .iter()
                    .find(|h| !is_social_or_directory_host(&h.url))
                    .map(|h| h.url.clone());

                for hit in ddg_hits {
                    if let Some(ref snip) = hit.snippet {
                        text_chunks.push(format!("[Pencarian: {}]\n{}", hit.title, snip));
                    }
                    if !sources.iter().any(|s| s.url == hit.url) {
                        sources.push(hit);
                    }
                }

                if fetched_official_url.is_none() {
                    if let Some(site_url) = candidate_site {
                        if let Ok((final_url, html)) =
                            fetch_public_text_capped(&client, &site_url, MAX_FETCH_BYTES).await
                        {
                            let parsed_url = Url::parse(&final_url).ok();
                            let page = extract_html_metadata_and_text(&html, parsed_url.as_ref());
                            deterministic.website = Some(final_url.clone());
                            for ld in &page.json_ld_profiles {
                                merge_profile_defaults(&mut deterministic, ld);
                            }
                            if deterministic.overview.is_none() {
                                deterministic.overview = page.meta_description;
                            }
                            if !page.clean_text.is_empty() {
                                text_chunks.push(format!(
                                    "[Website Ditemukan: {}]\n{}",
                                    final_url,
                                    truncate_chars(&page.clean_text, 6000)
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    if sources.is_empty() && text_chunks.is_empty() {
        return Err(AppError::BadGateway(
            "Scout server tidak dapat mengakses sumber publik untuk perusahaan ini. Coba isi URL website resmi atau tugaskan External Scout Agent via queue."
                .to_string(),
        ));
    }

    let combined_text = truncate_chars(&text_chunks.join("\n\n"), 14_000);

    // Fill deterministic heuristics from gathered text
    if deterministic.address.is_none() {
        deterministic.address = find_line_matching(&combined_text, &["jl.", "jalan ", "alamat:"]);
    }
    if deterministic.email.is_none() {
        deterministic.email = find_email_in_text(&combined_text);
    }
    if deterministic.phone.is_none() {
        deterministic.phone = find_phone_in_text(&combined_text);
    }
    if deterministic.vision.is_none() {
        deterministic.vision = find_line_matching(&combined_text, &["visi:", "visi "]);
    }
    if deterministic.overview.is_none() {
        let fallback_ov = sources
            .iter()
            .filter_map(|s| s.snippet.as_deref())
            .find(|s| s.trim().len() >= 25)
            .map(|s| truncate_chars(s.trim(), 480));
        deterministic.overview = fallback_ov;
    }

    // 4. Optional LLM structured JSON synthesis (strictly grounded, no hallucinations!)
    let mut final_profile = deterministic.clone();
    let mut llm_used = false;
    if config.llm_base_url.is_some() && config.llm_api_key.is_some() {
        let sys = "Kamu adalah Divisi Scout (Company Intel Analyst) diformat.id. \
Ekstrak profil perusahaan/instansi dalam Bahasa Indonesia formal (cocok untuk BAB II laporan PKL/KKN/LPJ) \
ke dalam JSON dengan skema CompanyProfileDto: \
{official_name, industry, address, city, website, phone, email, founded_year, overview, vision, mission[], products_services[], org_structure, operating_hours, additional_facts[]}. \
ATURAN KERAS: HANYA gunakan fakta yang benar-benar tertulis di teks sumber. Isi null atau [] jika tidak disebutkan. DILARANG mengarang alamat, telepon, tahun berdiri, visi, atau struktur organisasi.";
        let usr = format!(
            "Target perusahaan: {}\nPetunjuk lokasi: {}\nFokus field: {}\n\nSumber yang berhasil dikumpulkan:\n{}",
            company_name,
            location_hint.unwrap_or("-"),
            if focus_fields.is_empty() {
                "profil umum, alamat, visi/misi, kontak, struktur".to_string()
            } else {
                focus_fields.join(", ")
            },
            truncate_chars(&combined_text, 10_000)
        );
        if let Some(mut parsed) = llm::complete_json::<CompanyProfileDto>(config, sys, &usr).await {
            merge_profile_defaults(&mut parsed, &deterministic);
            final_profile = parsed;
            llm_used = true;
        }
    }

    let summary = auto_summary_from_profile(&final_profile, sources.len());
    let scrape_method = if methods.is_empty() {
        "builtin_web".to_string()
    } else if llm_used {
        format!("builtin:{}+llm", methods.join("+"))
    } else {
        format!("builtin:{}", methods.join("+"))
    };

    Ok(BuiltInScrapeOutcome {
        profile: final_profile,
        summary,
        sources,
        raw_excerpt: truncate_chars(&combined_text, 3_000),
        scrape_method,
        llm_used,
    })
}

pub fn infer_company_name_from_text(text: &str) -> Option<String> {
    let prefixes = [
        "PT. ",
        "PT ",
        "CV. ",
        "CV ",
        "UD. ",
        "UD ",
        "PD. ",
        "PD ",
        "Perum ",
        "RSUD ",
        "RS ",
        "Dinas ",
        "Kantor ",
        "Bank ",
        "Koperasi ",
        "Yayasan ",
        "Balai ",
        "Puskesmas ",
        "Politeknik ",
        "Universitas ",
        "SMK ",
        "SMA ",
        "Kelurahan ",
        "Kecamatan ",
        "Desa ",
        "Bengkel ",
        "Klinik ",
        "Hotel ",
    ];

    for line in text.lines() {
        let trimmed = line.trim();
        for prefix in prefixes {
            if let Some(pos) = find_ascii_ci_from(trimmed, &prefix.to_ascii_lowercase(), 0) {
                let boundary_ok = pos == 0 || !trimmed.as_bytes()[pos - 1].is_ascii_alphanumeric();
                if !boundary_ok {
                    continue;
                }
                let slice = &trimmed[pos..];
                let end = slice
                    .find([',', ';', '.', '(', '\n', '\r'])
                    .filter(|&i| i > prefix.len())
                    .unwrap_or(slice.len());
                let mut candidate = slice[..end].trim().trim_end_matches(':').trim().to_string();
                // Trim trailing common Indonesian connectors
                for stop in [
                    " selama ",
                    " pada ",
                    " dari ",
                    " di ",
                    " tanggal ",
                    " dengan ",
                    " yang ",
                ] {
                    if let Some(sp) = find_ascii_ci_from(&candidate, stop, prefix.len()) {
                        candidate.truncate(sp);
                        candidate = candidate.trim().to_string();
                    }
                }
                if candidate.chars().count() >= prefix.len() + 2 {
                    return Some(truncate_chars(&candidate, 80));
                }
            }
        }
    }
    None
}

pub fn format_company_profile_for_notes(
    profile: &CompanyProfileDto,
    sources: &[ScoutSourceDto],
) -> String {
    let mut lines = vec![
        SCOUT_NOTES_START.to_string(),
        format!(
            "Profil Perusahaan / Instansi: {}",
            profile.official_name.trim()
        ),
    ];
    if let Some(ref v) = profile
        .industry
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Bidang Usaha: {v}"));
    }
    if let Some(ref v) = profile
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Alamat: {v}"));
    }
    if let Some(ref v) = profile
        .city
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Kota / Lokasi: {v}"));
    }
    if let Some(ref v) = profile
        .website
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Website: {v}"));
    }
    let mut contacts = Vec::new();
    if let Some(p) = profile
        .phone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        contacts.push(format!("Telp {p}"));
    }
    if let Some(e) = profile
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        contacts.push(format!("Email {e}"));
    }
    if !contacts.is_empty() {
        lines.push(format!("Kontak: {}", contacts.join(" | ")));
    }
    if let Some(ref v) = profile
        .founded_year
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Tahun Berdiri: {v}"));
    }
    if let Some(ref v) = profile
        .overview
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Ringkasan Profil: {v}"));
    }
    if let Some(ref v) = profile
        .vision
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Visi: {v}"));
    }
    let missions: Vec<&str> = profile
        .mission
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if !missions.is_empty() {
        lines.push(format!("Misi: {}", missions.join("; ")));
    }
    let products: Vec<&str> = profile
        .products_services
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if !products.is_empty() {
        lines.push(format!("Produk & Layanan: {}", products.join(", ")));
    }
    if let Some(ref v) = profile
        .org_structure
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Struktur Organisasi: {v}"));
    }
    if let Some(ref v) = profile
        .operating_hours
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("Jam Operasional: {v}"));
    }
    let facts: Vec<&str> = profile
        .additional_facts
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if !facts.is_empty() {
        lines.push(format!("Fakta Tambahan: {}", facts.join("; ")));
    }
    let src_urls: Vec<&str> = sources
        .iter()
        .map(|s| s.url.trim())
        .filter(|s| !s.is_empty())
        .take(5)
        .collect();
    if !src_urls.is_empty() {
        lines.push(format!("Sumber: {}", src_urls.join(", ")));
    }
    lines.push(SCOUT_NOTES_END.to_string());
    lines.join("\n")
}

pub fn splice_company_intel_into_notes(existing_notes: &str, intel_block: &str) -> String {
    let trimmed_existing = existing_notes.trim();
    if let (Some(start), Some(end_rel)) = (
        existing_notes.find(SCOUT_NOTES_START),
        existing_notes
            .find(SCOUT_NOTES_START)
            .and_then(|s| existing_notes[s..].find(SCOUT_NOTES_END)),
    ) {
        let end = start + end_rel + SCOUT_NOTES_END.len();
        let before = existing_notes[..start].trim_end();
        let after = existing_notes[end..].trim_start();
        let mut parts = Vec::new();
        if !before.is_empty() {
            parts.push(before);
        }
        parts.push(intel_block);
        if !after.is_empty() {
            parts.push(after);
        }
        return parts.join("\n\n");
    }

    if trimmed_existing.is_empty() {
        intel_block.to_string()
    } else {
        format!("{trimmed_existing}\n\n{intel_block}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_public_http_url_blocks_ssrf_targets() {
        let blocked = [
            "http://127.0.0.1/admin",
            "http://localhost:8080/health",
            "http://169.254.169.254/latest/meta-data",
            "https://10.0.0.1/internal",
            "http://192.168.1.1",
            "http://100.64.0.1",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "http://metadata.google.internal/computeMetadata/v1/",
        ];
        for url in blocked {
            assert!(
                validate_public_http_url(url).is_err(),
                "Expected SSRF target to be blocked: {url}"
            );
        }

        assert!(validate_public_http_url("https://telkom.co.id").is_ok());
        assert!(validate_public_http_url("http://example.co.id/profil").is_ok());
    }

    #[test]
    fn test_extract_html_metadata_jsonld_and_clean_text() {
        let html = r#"
        <html>
          <head>
            <title>PT Nusantara Digital — Profil Perusahaan</title>
            <meta name="description" content="Perusahaan teknologi dan layanan jaringan di Bandung." />
            <script type="application/ld+json">
              {
                "@context": "https://schema.org",
                "@type": "Organization",
                "name": "PT Nusantara Digital",
                "telephone": "+62 22 5551234",
                "email": "halo@nusantaradigital.co.id",
                "address": {
                  "@type": "PostalAddress",
                  "streetAddress": "Jl. Asia Afrika No. 88",
                  "addressLocality": "Bandung",
                  "addressCountry": "ID"
                }
              }
            </script>
            <style>.hidden { display: none; }</style>
          </head>
          <body>
            <h1>Selamat Datang</h1>
            <a href="/tentang-kami">Tentang Kami</a>
            <p>Kami melayani transformasi digital sejak 2018.</p>
            <script>console.log('ignored');</script>
          </body>
        </html>
        "#;
        let base = Url::parse("https://nusantaradigital.co.id/").unwrap();
        let page = extract_html_metadata_and_text(html, Some(&base));
        assert_eq!(
            page.title.as_deref(),
            Some("PT Nusantara Digital — Profil Perusahaan")
        );
        assert!(page
            .meta_description
            .as_deref()
            .unwrap()
            .contains("layanan jaringan"));
        assert_eq!(page.json_ld_profiles.len(), 1);
        assert_eq!(
            page.json_ld_profiles[0].official_name,
            "PT Nusantara Digital"
        );
        assert!(page.json_ld_profiles[0]
            .address
            .as_deref()
            .unwrap()
            .contains("Jl. Asia Afrika No. 88"));
        assert_eq!(
            page.subpage_links,
            vec!["https://nusantaradigital.co.id/tentang-kami"]
        );
        assert!(page.clean_text.contains("transformasi digital sejak 2018"));
        assert!(!page.clean_text.contains("console.log"));
        assert!(!page.clean_text.contains("display: none"));
    }

    #[test]
    fn test_infer_company_name_and_idempotent_splice_into_notes() {
        let notes = "Kegiatan PKL di PT Nusantara Digital Solusi selama 30 hari.\nMulai 1 Mei.";
        assert_eq!(
            infer_company_name_from_text(notes).as_deref(),
            Some("PT Nusantara Digital Solusi")
        );

        let profile1 = CompanyProfileDto {
            official_name: "PT Nusantara Digital Solusi".to_string(),
            address: Some("Jl. Merdeka No. 10, Bandung".to_string()),
            ..Default::default()
        };
        let block1 = format_company_profile_for_notes(&profile1, &[]);
        let once = splice_company_intel_into_notes(notes, &block1);
        assert_eq!(once.matches(SCOUT_NOTES_START).count(), 1);
        assert!(once.contains("Jl. Merdeka No. 10"));

        let profile2 = CompanyProfileDto {
            official_name: "PT Nusantara Digital Solusi".to_string(),
            address: Some("Jl. Asia Afrika No. 88, Bandung".to_string()),
            ..Default::default()
        };
        let block2 = format_company_profile_for_notes(&profile2, &[]);
        let twice = splice_company_intel_into_notes(&once, &block2);
        assert_eq!(twice.matches(SCOUT_NOTES_START).count(), 1);
        assert!(twice.contains("Jl. Asia Afrika No. 88"));
        assert!(!twice.contains("Jl. Merdeka No. 10"));
    }
}
