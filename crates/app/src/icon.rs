//! The application icon and the identifier desktops use to find it.

use winit::window::{Icon, WindowAttributes};

/// Wayland `app_id` / X11 class. Must match `Icon=` and `StartupWMClass=` in
/// `packaging/linux/myterm.desktop`, which is how Linux desktops pick the icon.
// Only the Linux window setup and the tests read it; other platforms skip it.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub const APP_ID: &str = "myterm";

const ICON_SIZE: u32 = 64;
const ICON_RGBA: &[u8] = include_bytes!("../../../assets/icon/window-icon-64.rgba");

/// The window icon (X11, Windows). Wayland ignores it and uses [`APP_ID`].
pub fn window_icon() -> Option<Icon> {
    Icon::from_rgba(ICON_RGBA.to_vec(), ICON_SIZE, ICON_SIZE).ok()
}

/// Attach the icon and the application identifier to the window attributes.
#[cfg_attr(any(windows, target_os = "macos"), allow(unused_variables))]
pub fn apply(attributes: WindowAttributes, app_id: &str) -> WindowAttributes {
    let attributes = attributes.with_window_icon(window_icon());
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    let attributes = {
        use winit::platform::wayland::WindowAttributesExtWayland;
        use winit::platform::x11::WindowAttributesExtX11;
        WindowAttributesExtX11::with_name(
            WindowAttributesExtWayland::with_name(attributes, app_id, app_id),
            app_id,
            app_id,
        )
    };
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_rgba_matches_the_declared_size() {
        assert_eq!(ICON_RGBA.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
    }

    #[test]
    fn window_icon_is_built_from_the_embedded_image() {
        assert!(window_icon().is_some());
    }

    #[test]
    fn icon_is_not_blank() {
        let opaque = ICON_RGBA.chunks(4).filter(|px| px[3] > 0).count();
        assert!(opaque > 1000, "only {opaque} visible pixels");
    }

    #[test]
    fn desktop_entry_uses_the_same_identifier() {
        // `lines()` ignores CRLF, which Git may produce when checking out on Windows.
        let desktop = include_str!("../../../packaging/linux/myterm.desktop");
        for key in ["Icon", "StartupWMClass", "Exec"] {
            let expected = format!("{key}={APP_ID}");
            assert!(
                desktop.lines().any(|line| line == expected),
                "missing `{expected}`"
            );
        }
    }
}
