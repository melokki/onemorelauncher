//! OS icon lookup and decoding. Only bounded RGBA thumbnails cross the UI boundary.
use std::{io::Cursor, path::Path};

pub const ICON_SIZE: u32 = 64;
const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct IconPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn load(path: &Path) -> Option<IconPixels> {
    if !path.is_absolute() || !path.exists() {
        return None;
    }
    #[cfg(target_os = "macos")]
    { macos_icon(path) }
    #[cfg(target_os = "linux")]
    { linux_icon(path) }
}

/// Read plugin-owned artwork without executing plugin code. Invalid or missing
/// sidecars are presentation failures only. Limit both file and decoded size.
pub fn plugin_artwork(directory: &Path) -> Option<IconPixels> {
    use std::{fs, io::Read};
    use image::ImageDecoder;
    const MAX: u64 = 32 * 1024;
    let path = directory.join("icon.png");
    let metadata = fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX { return None; }
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX { return None; }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(256);
    limits.max_image_height = Some(256);
    limits.max_alloc = Some(2 * 1024 * 1024);
    let decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits).ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width > 256 || height > 256 { return None; }
    let thumb = image::DynamicImage::from_decoder(decoder).ok()?.thumbnail(ICON_SIZE, ICON_SIZE).to_rgba8();
    Some(IconPixels { width: thumb.width(), height: thumb.height(), rgba: thumb.into_raw() })
}

fn decode(bytes: Vec<u8>, format: image::ImageFormat) -> Option<IconPixels> {
    if bytes.len() > MAX_INPUT_BYTES { return None; }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let thumb = decoded.thumbnail(ICON_SIZE, ICON_SIZE).to_rgba8();
    Some(IconPixels { width: thumb.width(), height: thumb.height(), rgba: thumb.into_raw() })
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn macos_icon(path: &Path) -> Option<IconPixels> {
    use objc2::{AnyThread, rc::autoreleasepool};
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation,
        NSDeviceRGBColorSpace, NSGraphicsContext, NSWorkspace,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    // Draw only one small representation. TIFFRepresentation serializes every
    // representation before any of our decoder limits can take effect.
    let bytes = autoreleasepool(|_| {
        let name = NSString::from_str(path.to_str()?);
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&name);
        let side = ICON_SIZE as isize;
        // SAFETY: null planes ask AppKit to allocate and own the bitmap data.
        // The fixed dimensions, 8-bit RGBA and row stride are consistent.
        // The RGB color-space constant is supplied by AppKit.
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side,
                8, 4, true, false, NSDeviceRGBColorSpace, side * 4, 32,
            )?
        };
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(ICON_SIZE as f64, ICON_SIZE as f64));
        let previous = NSGraphicsContext::currentContext();
        NSGraphicsContext::setCurrentContext(Some(&context));
        icon.drawInRect_fromRect_operation_fraction(
            rect, NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
            NSCompositingOperation::Copy, 1.0,
        );
        NSGraphicsContext::setCurrentContext(previous.as_deref());
        // SAFETY: the empty dictionary contains no incorrectly typed properties.
        // Encode the small bitmap only, preserving alpha and channel ordering.
        let data = unsafe {
            bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?
        };
        Some(data.to_vec())
    })?;
    let pixels = decode(bytes, image::ImageFormat::Png)?;
    // Never cache a completely transparent result as a successful icon.
    pixels.rgba.chunks_exact(4).any(|pixel| pixel[3] != 0).then_some(pixels)
}

#[cfg(target_os = "linux")]
fn linux_icon(path: &Path) -> Option<IconPixels> {
    use std::{fs, path::PathBuf};
    let name = crate::applications::linux_icon_name(path)?;
    let direct = Path::new(&name);
    let icon_path = if direct.is_absolute() {
        direct.to_owned()
    } else {
        // Reject relative paths in an icon name; names are looked up in icon themes.
        if direct.components().count() != 1 || name == "." || name == ".." { return None; }
        let theme = gtk_icon_theme().unwrap_or_else(|| "hicolor".into());
        let name = name.strip_suffix(".png").or_else(|| name.strip_suffix(".svg")).unwrap_or(&name);
        let lookup = |theme: &str| freedesktop_icons::lookup(name).with_size(ICON_SIZE as u16).with_theme(theme).find();
        // No global unbounded lookup cache. The UI owns a bounded thumbnail cache.
        lookup(&theme).or_else(|| lookup("Adwaita")).or_else(|| {
            // Flatpak/Snap exports are not always in the desktop's XDG_DATA_DIRS.
            let mut roots = vec![PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"), PathBuf::from("/var/lib/snapd/desktop/icons")];
            if let Some(home) = std::env::var_os("HOME") { roots.push(PathBuf::from(home).join(".local/share/flatpak/exports/share/icons/hicolor")); }
            for root in roots {
                for size in ["64x64", "128x128", "48x48", "256x256", "512x512", "32x32", "scalable", ""] {
                    for ext in ["png", "svg"] {
                        let file = if size.is_empty() { root.join(format!("{name}.{ext}")) } else { root.join(size).join("apps").join(format!("{name}.{ext}")) };
                        if file.is_file() { return Some(file); }
                    }
                }
            }
            None
        })?
    };
    if !icon_path.is_absolute() || !icon_path.is_file() || fs::metadata(&icon_path).ok()?.len() > MAX_INPUT_BYTES as u64 { return None; }
    match icon_path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => decode(fs::read(icon_path).ok()?, image::ImageFormat::Png),
        // Optional system rasterizer. No bundled SVG engine or additional service.
        "svg" => {
            let output = std::process::Command::new("rsvg-convert")
                .args(["--width=64", "--height=64", "--keep-aspect-ratio", "--"])
                .arg(icon_path).output().ok()?;
            if !output.status.success() { return None; }
            decode(output.stdout, image::ImageFormat::Png)
        }
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn gtk_icon_theme() -> Option<String> {
    use std::path::PathBuf;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    for name in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        let Ok(source) = std::fs::read_to_string(config.join(name)) else { continue };
        for line in source.lines() {
            if let Some((key, value)) = line.split_once('=') && key.trim() == "gtk-icon-theme-name" && !value.trim().is_empty() {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    fn finder_icon_has_visible_bounded_pixels() {
        let path = Path::new("/System/Library/CoreServices/Finder.app");
        if !path.exists() { return; }
        let icon = std::thread::spawn(move || load(path)).join().unwrap().expect("Finder thumbnail");
        assert_eq!((icon.width, icon.height), (ICON_SIZE, ICON_SIZE));
        assert_eq!(icon.rgba.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        assert!(icon.rgba.chunks_exact(4).any(|pixel| pixel[3] != 0));
    }

    #[test]
    fn rejects_invalid_icon_bytes_and_relative_paths() {
        let format = image::ImageFormat::Png;
        assert!(decode(vec![0, 1, 2], format).is_none());
        assert!(load(Path::new("relative.app")).is_none());
    }
}

#[cfg(test)]
mod plugin_artwork_tests {
    use super::*;
    use image::{ImageEncoder, codecs::png::PngEncoder};
    #[test]
    fn validates_and_bounds_plugin_artwork() {
        let root = std::env::temp_dir().join(format!("oml-artwork-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("icon.png");
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes).write_image(&vec![128; 128 * 128 * 4], 128, 128, image::ExtendedColorType::Rgba8).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let pixels = plugin_artwork(&root).unwrap();
        assert_eq!((pixels.width, pixels.height), (64, 64));
        assert_eq!(pixels.rgba.len(), 64 * 64 * 4);
        std::fs::write(&path, [0; 16]).unwrap();
        assert!(plugin_artwork(&root).is_none());
        std::fs::write(&path, vec![0; 32 * 1024 + 1]).unwrap();
        assert!(plugin_artwork(&root).is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
