//! Lightweight native Win32 UI boundary.
//!
//! The first window is intentionally a diagnostic shell. It does not claim
//! to control the FxSound driver or apply effects until those backends exist.

pub const UI_BACKEND: &str = "native Win32";

/// Returns whether this build targets the intended desktop platform.
pub const fn is_supported_desktop_target() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}

/// Start the native Windows desktop shell.
#[cfg(windows)]
pub fn run_native_window(initial_settings: rustysound_core::AppSettings) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, ShowWindow,
        TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, MSG, SW_SHOW, WM_COMMAND, WM_DESTROY,
        WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE, SetWindowTextW,
    };

    static SETTINGS: OnceLock<Mutex<rustysound_core::AppSettings>> = OnceLock::new();
    const TOGGLE_EFFECTS_ID: usize = 1001;
    const NEXT_PRESET_ID: usize = 1002;

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_COMMAND {
            let command_id = (wparam & 0xffff) as usize;
            if let Some(settings) = SETTINGS.get() {
                if let Ok(mut settings) = settings.lock() {
                    match command_id {
                        TOGGLE_EFFECTS_ID => settings.effects.enabled = !settings.effects.enabled,
                        NEXT_PRESET_ID => {
                            let current = rustysound_core::BUILT_IN_PRESETS
                                .iter()
                                .position(|preset| preset.name == settings.selected_preset)
                                .unwrap_or(0);
                            let next = (current + 1) % rustysound_core::BUILT_IN_PRESETS.len();
                            settings.apply_preset(rustysound_core::BUILT_IN_PRESETS[next].name);
                        }
                        _ => {}
                    }
                    if let Some(path) = rustysound_core::SettingsStore::default_path() {
                        let _ = rustysound_core::SettingsStore::new(path).save(&settings);
                    }
                    let title = wide(OsStr::new(&format!(
                        "RustySound — {} — Effects {}",
                        settings.selected_preset,
                        if settings.effects.enabled { "ON" } else { "OFF" }
                    )));
                    SetWindowTextW(hwnd, title.as_ptr());
                }
            }
            return 0;
        }
        if message == WM_DESTROY {
            windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }

    unsafe {
        let instance = GetModuleHandleW(null());
        if instance.is_null() {
            return Err("GetModuleHandleW failed".to_owned());
        }

        let class_name = wide(OsStr::new("RustySoundNativeWindow"));
        let title_text = SETTINGS\n            .get()\n            .and_then(|state| state.lock().ok())\n            .map(|settings| {\n                format!(\n                    "RustySound — {} — Effects {}",\n                    settings.selected_preset,\n                    if settings.effects.enabled { "ON" } else { "OFF" }\n                )\n            })\n            .unwrap_or_else(|| "RustySound".to_owned());
        let title = wide(OsStr::new(&title_text));
        let heading = wide(OsStr::new("RustySound"));
        let subtitle = wide(OsStr::new("Native Windows interface — development build"));
        let audio_status = wide(OsStr::new(
            "Audio: WASAPI endpoint enumeration is available; live routing is not connected yet.",
        ));
        let dsp_status = wide(OsStr::new(
            "DSP: original FxSound processing engine is not connected yet.",
        ));
        let memory_status = wide(OsStr::new(
            "Memory: benchmark baseline and live measurements are still pending.",
        ));

        let window_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: 6 as windows_sys::Win32::Graphics::Gdi::HBRUSH,
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
        };

        if RegisterClassW(&window_class) == 0 {
            return Err("RegisterClassW failed".to_owned());
        }

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            720,
            360,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW failed".to_owned());
        }

        let static_class = wide(OsStr::new("STATIC"));
        let labels = [
            (heading.as_ptr(), 28, 24, 620, 42),
            (subtitle.as_ptr(), 28, 78, 620, 28),
            (audio_status.as_ptr(), 28, 136, 650, 28),
            (dsp_status.as_ptr(), 28, 180, 650, 28),
            (memory_status.as_ptr(), 28, 224, 650, 28),
        ];

        for (text, x, y, width, height) in labels {
            let child = CreateWindowExW(
                0,
                static_class.as_ptr(),
                text,
                WS_CHILD | WS_VISIBLE,
                x,
                y,
                width,
                height,
                hwnd,
                null_mut(),
                instance,
                null_mut(),
            );
            if child.is_null() {
                return Err("CreateWindowExW failed while creating a native label".to_owned());
            }
        }

        let button_class = wide(OsStr::new("BUTTON"));
        let toggle_label = wide(OsStr::new("Toggle effects"));
        let preset_label = wide(OsStr::new("Next preset"));
        for (text, id, x) in [(toggle_label.as_ptr(), TOGGLE_EFFECTS_ID, 28), (preset_label.as_ptr(), NEXT_PRESET_ID, 190)] {
            let button = CreateWindowExW(0, button_class.as_ptr(), text, WS_CHILD | WS_VISIBLE | 0x0000_0000, x, 280, 145, 34, hwnd, id as _, instance, null_mut());
            if button.is_null() {
                return Err("CreateWindowExW failed while creating a settings button".to_owned());
            }
        }

        ShowWindow(hwnd, SW_SHOW);

        let mut message: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut message, null_mut(), 0, 0);
            if result == -1 {
                return Err("GetMessageW failed".to_owned());
            }
            if result == 0 {
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    Ok(())
}

/// The native Win32 shell is unavailable on non-Windows targets.
#[cfg(not(windows))]
pub fn run_native_window(_initial_settings: rustysound_core::AppSettings) -> Result<(), String> {
    Err("RustySound's native UI is supported only on Windows".to_owned())
}
