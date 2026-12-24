use crate::error::AppError;

#[derive(Debug, Clone)]
pub struct ValidatedImage {
    pub mime_type: &'static str,
    pub ext: &'static str,
    pub width: i64,
    pub height: i64,
    pub size_bytes: i64,
}

/// Validates image bytes purely via magic bytes and header dimensions without re-encoding.
/// This keeps memory usage low on constrained containers like Hack Club Nest (2 GB RAM).
pub fn validate_image_bytes(
    bytes: &[u8],
    max_slide_bytes: usize,
) -> Result<ValidatedImage, AppError> {
    if bytes.is_empty() {
        return Err(AppError::BadRequest(
            "Uploaded slide file is empty".to_string(),
        ));
    }

    if bytes.len() > max_slide_bytes {
        return Err(AppError::PayloadTooLarge(format!(
            "Slide size ({} bytes) exceeds maximum allowed limit ({max_slide_bytes} bytes)",
            bytes.len()
        )));
    }

    let (mime_type, ext) = sniff_image_type(bytes).ok_or_else(|| {
        AppError::BadRequest(
            "Unsupported file format: only PNG, JPEG, and WebP images are allowed".to_string(),
        )
    })?;

    let dims = imagesize::blob_size(bytes)
        .map_err(|e| AppError::BadRequest(format!("Unable to read image dimensions: {e}")))?;

    if dims.width == 0 || dims.height == 0 {
        return Err(AppError::BadRequest(
            "Image dimensions must be greater than zero".to_string(),
        ));
    }

    Ok(ValidatedImage {
        mime_type,
        ext,
        width: dims.width as i64,
        height: dims.height as i64,
        size_bytes: bytes.len() as i64,
    })
}

fn sniff_image_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    // PNG signature: 89 50 4E 47 0D 0A 1A 0A
    if bytes.len() >= 8 && bytes[0..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("image/png", "png"));
    }

    // JPEG signature: FF D8 FF
    if bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some(("image/jpeg", "jpg"));
    }

    // WebP signature: "RIFF" <4 bytes> "WEBP"
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }

    None
}

pub fn sanitize_filename(raw: Option<&str>, fallback: &str) -> String {
    let name = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback);

    let base = name.rsplit(['/', '\\']).next().unwrap_or(fallback);

    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '"')
        .take(160)
        .collect();

    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}
