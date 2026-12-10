//! Native clipping for the launcher's opaque software-rendered surface.
use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSView};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Clip the entire content view, including the renderer's backing layers.
/// Call on the GUI thread while the window handle is borrowed by the toolkit.
#[allow(unsafe_code)]
pub fn round_launcher_window(
    window: &(impl HasWindowHandle + ?Sized),
    radius: f64,
) -> Result<(), String> {
    let _main_thread = MainThreadMarker::new().ok_or("Window shaping requires the main thread")?;
    if !radius.is_finite() || radius < 0.0 {
        return Err("Invalid window corner radius".into());
    }
    let handle = window.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("Expected an AppKit window handle".into());
    };
    // SAFETY: AppKitWindowHandle guarantees a live NSView for the borrowed
    // WindowHandle. We checked the main thread and do not retain the pointer
    // or use it after the callback returns.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let window = view.window().ok_or("Launcher view has no window")?;
    let content = window.contentView().ok_or("Launcher window has no content view")?;
    content.setWantsLayer(true);
    let layer = content.layer().ok_or("Launcher content has no backing layer")?;
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    layer.setOpaque(false);
    layer.setCornerRadius(radius);
    layer.setMasksToBounds(true);
    window.invalidateShadow();
    Ok(())
}
