//! Optional plugin-owned PNG sidecar. No plugin code is executed to obtain artwork.
use std::{fs::{self, File}, io::{self, Cursor, Read}, path::Path};
use image::ImageDecoder;

pub const NAME: &str = "icon.png";
pub const MAX_BYTES: usize = 32 * 1024;
pub const MAX_DIMENSION: u32 = 256;

pub fn decode(bytes: &[u8]) -> Option<iced::widget::image::Handle> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES { return None; }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(2 * 1024 * 1024);
    let decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes),limits).ok()?;
    let (w,h) = decoder.dimensions();
    if w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION { return None; }
    let rgba = image::DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    Some(iced::widget::image::Handle::from_rgba(w,h,rgba.into_raw()))
}

/// Both sources have already passed bounded PNG validation. Prefer the installed
/// artwork, but older installed versions may not supply one yet.
pub fn preferred<'a>(installed: Option<&'a [u8]>, offered: Option<&'a [u8]>) -> Option<&'a [u8]> {
    installed.or(offered)
}

/// Invalid or missing icons are presentation failures, not installation failures.
pub fn read(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_BYTES as u64 { return None; }
    let mut bytes = Vec::new();
    File::open(path).ok()?.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes).ok()?;
    decode(&bytes)?;
    Some(bytes)
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    if decode(bytes).is_none() { return Err(io::Error::other("Invalid plugin PNG")); }
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
pub(crate) fn test_png(w: u32, h: u32, shade: u8) -> Vec<u8> {
    use image::{ImageEncoder, codecs::png::PngEncoder};
    let mut out = Vec::new();
    PngEncoder::new(&mut out).write_image(&vec![shade; (w*h*4) as usize],w,h,image::ExtendedColorType::Rgba8).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn available_artwork_is_used_for_an_older_installed_package() {
        let installed = test_png(16, 16, 128);
        let available = test_png(16, 16, 255);
        assert_eq!(preferred(None, Some(&available)), Some(available.as_slice()));
        assert_eq!(preferred(Some(&installed), Some(&available)), Some(installed.as_slice()));
        assert_eq!(preferred(Some(&installed), None), Some(installed.as_slice()));
        assert_eq!(preferred(None, None), None);
    }
    #[test]
    fn bounds_and_format_are_checked() {
        assert!(decode(&test_png(128,128,255)).is_some());
        assert!(decode(&test_png(257,1,255)).is_none());
        assert!(decode(&[0; 32]).is_none());
        assert!(decode(&vec![0; MAX_BYTES+1]).is_none());
    }
}
