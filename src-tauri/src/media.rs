use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::path::Path;

pub const THUMB_MAX_PX: u32 = 900;
pub const THUMB_JPEG_QUALITY: u8 = 72;

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn mime_for_ext(ext: &str) -> &'static str {
    match ext.trim_start_matches('.').to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "heic" => "image/heic",
        _ => "application/octet-stream",
    }
}

pub fn is_supported_image_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "heic")
    )
}

/// Extract EXIF capture timestamp formatted as "YYYY-MM-DD HH:MM" (cross-platform pure Rust).
pub fn extract_exif_captured_at(bytes: &[u8], fallback_path: Option<&Path>) -> String {
    let mut reader = Cursor::new(bytes);
    if let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) {
        for tag in [
            exif::Tag::DateTimeOriginal,
            exif::Tag::DateTimeDigitized,
            exif::Tag::DateTime,
        ] {
            if let Some(field) = exif.get_field(tag, exif::In::PRIMARY) {
                let raw = field.display_value().to_string();
                let formatted = normalize_exif_datetime(&raw);
                if !formatted.is_empty() {
                    return formatted;
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(p) = fallback_path {
            return extract_exif_sips_macos(p);
        }
    }
    let _ = fallback_path;
    String::new()
}

fn normalize_exif_datetime(raw: &str) -> String {
    let s = raw.trim().trim_matches('"');
    if s.len() < 16 {
        return String::new();
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 16
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && (bytes[4] == b':' || bytes[4] == b'-')
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
        && (bytes[7] == b':' || bytes[7] == b'-')
        && bytes[8..10].iter().all(|b| b.is_ascii_digit())
        && (bytes[10] == b' ' || bytes[10] == b'T')
        && bytes[11..13].iter().all(|b| b.is_ascii_digit())
        && bytes[13] == b':'
        && bytes[14..16].iter().all(|b| b.is_ascii_digit())
    {
        return format!(
            "{}-{}-{} {}:{}",
            &s[0..4],
            &s[5..7],
            &s[8..10],
            &s[11..13],
            &s[14..16]
        );
    }
    String::new()
}

#[cfg(target_os = "macos")]
fn extract_exif_sips_macos(path: &Path) -> String {
    let Ok(out) = std::process::Command::new("/usr/bin/sips")
        .args(["-g", "creation"])
        .arg(path)
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("creation:") {
            let val = rest.trim();
            if !val.is_empty() && !matches!(val.to_lowercase().as_str(), "<nil>" | "nil" | "none") {
                let norm = normalize_exif_datetime(val);
                if !norm.is_empty() {
                    return norm;
                }
            }
        }
    }
    String::new()
}

/// Decode bytes and write a crisp max-900px JPEG preview atomically.
pub fn write_thumbnail(raw_bytes: &[u8], dest_thumb: &Path, src_ext: &str) -> Result<(), String> {
    if let Some(parent) = dest_thumb.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    if let Ok(img) = image::load_from_memory(raw_bytes) {
        let (w, h) = (img.width(), img.height());
        let resized = if w > THUMB_MAX_PX || h > THUMB_MAX_PX {
            img.resize(THUMB_MAX_PX, THUMB_MAX_PX, FilterType::Triangle)
        } else {
            img
        };
        let rgb = resized.to_rgb8();
        let tmp = dest_thumb.with_extension("jpg.tmp");
        let mut out_bytes = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut out_bytes, THUMB_JPEG_QUALITY);
        enc.encode(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        fs::write(&tmp, &out_bytes).map_err(|e| e.to_string())?;
        fs::rename(&tmp, dest_thumb).map_err(|e| e.to_string())?;
        return Ok(());
    }

    // macOS fallback for HEIC screenshots via built-in `sips`
    #[cfg(target_os = "macos")]
    {
        if src_ext.eq_ignore_ascii_case("heic") {
            let tmp_in = dest_thumb.with_extension("heic.tmp");
            let tmp_out = dest_thumb.with_extension("jpg.tmp");
            fs::write(&tmp_in, raw_bytes).map_err(|e| e.to_string())?;
            let status = std::process::Command::new("/usr/bin/sips")
                .args([
                    "-s", "format", "jpeg",
                    "-s", "formatOptions", "72",
                    "-Z", "900",
                ])
                .arg(&tmp_in)
                .arg("--out")
                .arg(&tmp_out)
                .output();
            let _ = fs::remove_file(&tmp_in);
            if let Ok(o) = status {
                if o.status.success() && tmp_out.exists() {
                    fs::rename(&tmp_out, dest_thumb).map_err(|e| e.to_string())?;
                    return Ok(());
                }
            }
            let _ = fs::remove_file(&tmp_out);
        }
    }

    let _ = src_ext;
    // Fallback: persist raw bytes so the item is never lost
    let tmp = dest_thumb.with_extension("raw.tmp");
    fs::write(&tmp, raw_bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dest_thumb).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn disk_bytes(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}
