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
pub fn run_native_window() -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, ShowWindow,
        TranslateMessage, UpdateWindow, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, MSG, SW_SHOW,
        WM_DESTROY, WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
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
        let title = wide(OsStr::new("RustySound — Rust audio engine"));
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
            hbrBackground: (windows_sys::Win32::UI::WindowsAndMessaging::COLOR_WINDOW + 1)
                as windows_sys::Win32::Graphics::Gdi::HBRUSH,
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

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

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
pub fn run_native_window() -> Result<(), String> {
    Err("RustySound's native UI is supported only on Windows".to_owned())
}
