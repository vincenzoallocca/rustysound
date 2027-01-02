//! Lightweight native Win32 UI for RustySound.
//!
//! Uses pure Win32 common controls (zero WebView/JUCE/Electron overhead) to
//! control the live WASAPI loopback engine and original FxSound DfxDsp.

pub const UI_BACKEND: &str = "native Win32";

#[derive(Debug, Clone)]
pub struct UiDeviceItem {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UiStatus {
    pub running: bool,
    pub status_text: String,
    pub detail_text: String,
    pub routing_hint: String,
    pub peak_level: f32,
    /// Changes by itself when the user picks another output in Windows.
    pub output_device_id: Option<String>,
}

/// Host callbacks implemented by `rustysound-app` so the UI crate stays
/// independent of the audio and DSP crates.
pub trait UiBackend {
    fn list_output_devices(&mut self) -> Vec<UiDeviceItem>;
    fn is_engine_running(&self) -> bool;
    fn start_engine(&mut self, settings: &rustysound_core::AppSettings);
    fn stop_engine(&mut self);
    fn set_output_device(&mut self, output_device_id: Option<String>);
    fn apply_settings(&mut self, settings: &rustysound_core::AppSettings);
    fn status(&self) -> UiStatus;
}

/// Returns whether this build targets the intended desktop platform.
pub const fn is_supported_desktop_target() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}

#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod win32_ui;

/// Claim the single instance, or bring the window of the running one to the front.
#[cfg(windows)]
pub fn activate_running_window() -> bool {
    win32_ui::activate_running_window()
}

#[cfg(not(windows))]
pub fn activate_running_window() -> bool {
    false
}

/// Start the native Windows control window wired to the supplied backend.
#[cfg(windows)]
pub fn run_native_window(
    initial_settings: rustysound_core::AppSettings,
    backend: Box<dyn UiBackend>,
    in_tray: bool,
) -> Result<(), String> {
    win32_ui::run(initial_settings, backend, in_tray)
}

/// The native Win32 window is unavailable on non-Windows targets.
#[cfg(not(windows))]
pub fn run_native_window(
    _initial_settings: rustysound_core::AppSettings,
    _backend: Box<dyn UiBackend>,
    _in_tray: bool,
) -> Result<(), String> {
    Err("RustySound's native UI is supported only on Windows".to_owned())
}
