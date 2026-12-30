use image::codecs::jpeg::JpegEncoder;
use image::ImageFormat;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

const IMAGE_FORMATS: &[&str] = &["png", "jpg", "webp", "ico", "bmp"];

#[derive(Debug, Clone)]
pub struct FileMeta {
    pub name: String,
    pub ext: String,
    pub size_bytes: u64,
    pub supported_formats: Vec<String>,
}

fn normalize_ext(path: &Path) -> String {
    let raw = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if raw == "jpeg" {
        "jpg".to_string()
    } else {
        raw
    }
}

pub fn get_supported_formats(path: &str) -> Vec<String> {
    let ext = normalize_ext(Path::new(path));
    if !IMAGE_FORMATS.contains(&ext.as_str()) {
        return Vec::new();
    }
    IMAGE_FORMATS
        .iter()
        .filter(|&&f| f != ext)
        .map(|s| s.to_uppercase())
        .collect()
}

pub fn get_file_info(path: &str) -> Result<FileMeta, String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err("File not found".to_string());
    }
    let meta = fs::metadata(p).map_err(|e| format!("Cannot read metadata: {e}"))?;
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_string();
    let ext = normalize_ext(p).to_uppercase();
    let supported_formats = get_supported_formats(path);
    Ok(FileMeta {
        name,
        ext,
        size_bytes: meta.len(),
        supported_formats,
    })
}

fn unique_output_path(input: &Path, target_ext: &str) -> Result<PathBuf, String> {
    let parent = input
        .parent()
        .ok_or_else(|| "Cannot determine output directory".to_string())?;
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");

    let candidate = parent.join(format!("{stem}.{target_ext}"));
    if !candidate.exists() {
        return Ok(candidate);
    }
    let converted = parent.join(format!("{stem}_converted.{target_ext}"));
    if !converted.exists() {
        return Ok(converted);
    }
    for i in 2..=999 {
        let numbered = parent.join(format!("{stem}_converted_{i}.{target_ext}"));
        if !numbered.exists() {
            return Ok(numbered);
        }
    }
    Err("Could not generate a unique output filename".to_string())
}

pub fn convert_file_sync(
    input_path: &str,
    target_format: &str,
    quality: u8,
) -> Result<String, String> {
    let input = Path::new(input_path);
    if !input.exists() {
        return Err("Source file does not exist".to_string());
    }

    let target_ext = match target_format.to_ascii_lowercase().as_str() {
        "jpeg" | "jpg" => "jpg",
        "png" => "png",
        "webp" => "webp",
        "ico" => "ico",
        "bmp" => "bmp",
        other => return Err(format!("Unsupported format: {other}")),
    };

    let img = image::open(input).map_err(|e| format!("Decode failed: {e}"))?;
    let output_path = unique_output_path(input, target_ext)?;

    match target_ext {
        "jpg" => {
            let file =
                File::create(&output_path).map_err(|e| format!("Create failed: {e}"))?;
            let writer = BufWriter::new(file);
            let rgb = img.to_rgb8();
            let mut encoder = JpegEncoder::new_with_quality(writer, quality.clamp(1, 100));
            encoder
                .encode_image(&rgb)
                .map_err(|e| format!("Encode failed: {e}"))?;
        }
        "ico" => {
            let resized = if img.width() > 256 || img.height() > 256 {
                img.thumbnail(256, 256)
            } else {
                img
            };
            resized
                .save_with_format(&output_path, ImageFormat::Ico)
                .map_err(|e| format!("Save ICO failed: {e}"))?;
        }
        "png" => img
            .save_with_format(&output_path, ImageFormat::Png)
            .map_err(|e| format!("Save PNG failed: {e}"))?,
        "webp" => img
            .save_with_format(&output_path, ImageFormat::WebP)
            .map_err(|e| format!("Save WEBP failed: {e}"))?,
        "bmp" => img
            .save_with_format(&output_path, ImageFormat::Bmp)
            .map_err(|e| format!("Save BMP failed: {e}"))?,
        _ => unreachable!(),
    }

    Ok(output_path.to_string_lossy().to_string())
}

pub fn reveal_in_explorer(path: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .args(["/select,", path])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(parent) = Path::new(path).parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

pub fn open_path(path: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", path])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}
