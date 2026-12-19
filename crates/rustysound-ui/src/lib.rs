//! Lightweight native Win32 UI boundary.
//!
//! The current native shell edits and persists application preferences.
//! Audio routing and the original FxSound DSP are not connected yet.

use std::sync::{Mutex, OnceLock};

pub const UI_BACKEND: &str = "native Win32";

static SETTINGS: OnceLock<Mutex<rustysound_core::AppSettings>> = OnceLock::new();

const TOGGLE_EFFECTS_ID: usize = 1001;
const NEXT_PRESET_ID: usize = 1002;

/// Returns whether this build targets the intended desktop platform.
pub const fn is_supported_desktop_target() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
unsafe extern "system" fn window_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, PostQuitMessage, SetWindowTextW, WM_COMMAND, WM_DESTROY,
    };

    if message == WM_COMMAND {
        let command_id = (wparam & 0xffff) as usize;
        if let Some(state) = SETTINGS.get() {
            if let Ok(mut settings) = state.lock() {
                match command_id {
                    TOGGLE_EFFECTS_ID => {
                        settings.effects.enabled = !settings.effects.enabled;
                    }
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

                let save_result = rustysound_core::SettingsStore::default_path()
                    .map(rustysound_core::SettingsStore::new)
                    .map(|store| store.save(&settings));
                let title_text = if matches!(save_result, Some(Err(_))) {
                    "RustySound — settings save failed".to_owned()
                } else {
                    format!(
                        "RustySound — {} — Effects {}",
                        settings.selected_preset,
                        if settings.effects.enabled {\n                            "ON"\n                        } else {\n                            "OFF"\n                        }
                    )
                };
                let title = wide(&title_text);
                SetWindowTextW(hwnd, title.as_ptr());
            }
        }
        return 0;
    }

    if message == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }

    DefWindowProcW(hwnd, message, wparam, lparam)
}

/// Start the native Windows settings window.
#[cfg(windows)]
pub fn run_native_window(initial_settings: rustysound_core::AppSettings) -> Result<(), String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, RegisterClassW, ShowWindow,
        TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, MSG, SW_SHOW, WNDCLASSW,
        WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    let _ = SETTINGS.set(Mutex::new(initial_settings));

    unsafe {
        let instance = GetModuleHandleW(null());
        if instance.is_null() {
            return Err("GetModuleHandleW failed".to_owned());
        }

        let class_name = wide("RustySoundNativeWindow");
        let title_text = SETTINGS
            .get()
            .and_then(|state| state.lock().ok())
            .map(|settings| {
                format!(
                    "RustySound — {} — Effects {}",
                    settings.selected_preset,
                    if settings.effects.enabled {\n                        "ON"\n                    } else {\n                        "OFF"\n                    }
                )
            })
            .unwrap_or_else(|| "RustySound".to_owned());
        let title = wide(&title_text);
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

        let static_class = wide("STATIC");
        let labels = [
            (
                wide("RustySound"),
                28,
                24,
                620,
                42,
            ),
            (
                wide("Native Windows interface — development build"),
                28,
                78,
                620,
                28,
            ),
            (
                wide("Audio: WASAPI endpoint detection is available; live routing is pending."),
                28,
                136,
                650,
                28,
            ),
            (
                wide("DSP: settings can be configured; original FxSound DSP is not connected."),
                28,
                180,
                650,
                28,
            ),
            (
                wide("Use the buttons to toggle effects or cycle and save built-in presets."),
                28,
                224,
                650,
                28,
            ),
        ];

        for (text, x, y, width, height) in labels {
            let child = CreateWindowExW(
                0,
                static_class.as_ptr(),
                text.as_ptr(),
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

        let button_class = wide("BUTTON");
        let buttons = [
            (wide("Toggle effects"), TOGGLE_EFFECTS_ID, 28),
            (wide("Next preset"), NEXT_PRESET_ID, 190),
        ];
        for (text, id, x) in buttons {
            let button = CreateWindowExW(
                0,
                button_class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                x,
                280,
                145,
                34,
                hwnd,
                id as _,
                instance,
                null_mut(),
            );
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

/// The native Win32 settings window is unavailable on non-Windows targets.
#[cfg(not(windows))]
pub fn run_native_window(_initial_settings: rustysound_core::AppSettings) -> Result<(), String> {
    Err("RustySound's native UI is supported only on Windows".to_owned())
}
