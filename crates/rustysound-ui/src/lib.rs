//! Native Windows UI boundary. The target is Win32, not a webview or
//! cross-platform widget runtime.

pub const UI_BACKEND: &str = "Win32 (planned)";

/// Returns whether this build targets the intended desktop platform.
pub const fn is_supported_desktop_target() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}
