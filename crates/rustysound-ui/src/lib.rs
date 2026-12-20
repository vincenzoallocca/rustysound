//! Lightweight native Win32 UI for RustySound.
//!
//! Uses pure Win32 common controls (zero WebView/JUCE/Electron overhead) to
//! control the live WASAPI loopback engine and original FxSound DfxDsp.

pub const UI_BACKEND: &str = "native Win32";

#[derive(Debug, Clone)]
pub struct UiDeviceItem {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct UiStatus {
    pub running: bool,
    pub status_text: String,
    pub detail_text: String,
    pub routing_hint: String,
    pub peak_level: f32,
}

/// Host callbacks implemented by `rustysound-app` so the UI crate stays
/// independent of the audio and DSP crates.
pub trait UiBackend {
    fn list_output_devices(&mut self) -> Vec<UiDeviceItem>;
    fn is_engine_running(&self) -> bool;
    fn start_engine(&mut self, output_device_id: Option<String>);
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
mod win32_ui {
    use super::{UiBackend, UiDeviceItem};
    use rustysound_core::{AppSettings, SettingsStore, BUILT_IN_PRESETS, EQ_BANDS, EQ_BAND_LABELS};
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateFontW, CreateSolidBrush, DeleteObject, GetStockObject, SetBkMode, SetTextColor,
        CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, FW_BOLD,
        FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, TRANSPARENT, WHITE_BRUSH,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{
        InitCommonControlsEx, ICC_BAR_CLASSES, ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX,
        PBM_SETPOS, PBM_SETRANGE32, TBM_SETPOS, TBM_SETRANGE, TBM_SETTICFREQ, TBS_AUTOTICKS,
        TBS_HORZ, TBS_VERT, TB_ENDTRACK,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, PostQuitMessage,
        RegisterClassW, SendMessageW, SetTimer, SetWindowTextW, ShowWindow, TranslateMessage,
        BS_PUSHBUTTON, CBN_SELCHANGE, CBS_DROPDOWNLIST, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, MSG,
        SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_HSCROLL, WM_SETFONT,
        WM_TIMER, WM_VSCROLL, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX,
        WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    const ID_START_STOP: usize = 1001;
    const ID_TOGGLE_EFFECTS: usize = 1002;
    const ID_PRESET_COMBO: usize = 1003;
    const ID_OUTPUT_COMBO: usize = 1004;
    const ID_REFRESH_DEVICES: usize = 1005;
    const ID_RESET_EQ: usize = 1006;
    const ID_OPEN_SOUND_SETTINGS: usize = 1007;

    const ID_FX_BASE: usize = 1100; // 1100..=1104
    const ID_MASTER_GAIN: usize = 1110;
    const ID_EQ_BASE: usize = 1200; // 1200..=1209

    const TIMER_STATUS_ID: usize = 1;

    // Win32 combobox, trackbar, and static control constants
    const CB_ADDSTRING: u32 = 0x0143;
    const CB_RESETCONTENT: u32 = 0x014B;
    const CB_SETCURSEL: u32 = 0x014E;
    const CB_GETCURSEL: u32 = 0x0147;
    const TBM_GETPOS: u32 = 0x0400;
    const SS_LEFT: u32 = 0x0000;
    const SS_CENTER: u32 = 0x0001;
    const SS_RIGHT: u32 = 0x0002;

    const FX_LABELS: [&str; 5] = [
        "Clarity",
        "Ambience",
        "Surround",
        "Dynamic Boost",
        "Bass Boost",
    ];

    const BG_COLOR: COLORREF = 0x001E_1917; // subtle warm dark slate (BGR)
    const TEXT_COLOR: COLORREF = 0x00F4_F2F0;
    const MUTED_TEXT_COLOR: COLORREF = 0x00BA_B2AC;
    const ACCENT_COLOR: COLORREF = 0x007E_C8FF;

    fn wide(value: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn make_lparam(lo: u16, hi: u16) -> LPARAM {
        ((u32::from(hi) << 16) | u32::from(lo)) as isize
    }

    struct AppUiState {
        settings: AppSettings,
        backend: Box<dyn UiBackend>,
        devices: Vec<UiDeviceItem>,
        hwnd: HWND,
        status_label: HWND,
        detail_label: HWND,
        hint_label: HWND,
        start_stop_btn: HWND,
        effects_btn: HWND,
        preset_combo: HWND,
        output_combo: HWND,
        peak_bar: HWND,
        fx_sliders: [HWND; 5],
        fx_values: [HWND; 5],
        master_slider: HWND,
        master_value: HWND,
        eq_sliders: [HWND; EQ_BANDS],
        eq_values: [HWND; EQ_BANDS],
        updating_controls: bool,
        font_title: HFONT,
        font_section: HFONT,
        font_body: HFONT,
        font_small: HFONT,
        bg_brush: HBRUSH,
        last_status_text: String,
        last_detail_text: String,
        last_hint_text: String,
        last_running: Option<bool>,
    }

    thread_local! {
        static UI_STATE: RefCell<Option<AppUiState>> = const { RefCell::new(None) };
    }

    fn save_settings(settings: &AppSettings) {
        if let Some(path) = SettingsStore::default_path() {
            let store = SettingsStore::new(path);
            let _ = store.save(settings);
        }
    }

    unsafe fn set_text(hwnd: HWND, text: &str) {
        if !hwnd.is_null() {
            let w = wide(text);
            SetWindowTextW(hwnd, w.as_ptr());
        }
    }

    unsafe fn set_font(hwnd: HWND, font: HFONT) {
        if !hwnd.is_null() && !font.is_null() {
            SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
        }
    }

    unsafe fn create_ui_font(height: i32, weight: i32) -> HFONT {
        let face = wide("Segoe UI");
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_SWISS) as u32,
            face.as_ptr(),
        )
    }

    unsafe fn sync_controls_from_settings(state: &mut AppUiState) {
        state.updating_controls = true;

        set_text(
            state.effects_btn,
            if state.settings.effects.enabled {
                "Effects: ON"
            } else {
                "Effects: OFF"
            },
        );

        let fx = state.settings.fx.as_array();
        for i in 0..5 {
            let pos = (fx[i] * 10.0).round().clamp(0.0, 100.0) as isize;
            SendMessageW(state.fx_sliders[i], TBM_SETPOS, 1, pos);
            set_text(state.fx_values[i], &format!("{:.1}", fx[i]));
        }

        let master_pos = ((state.settings.effects.master_gain_db + 12.0) * 10.0)
            .round()
            .clamp(0.0, 240.0) as isize;
        SendMessageW(state.master_slider, TBM_SETPOS, 1, master_pos);
        set_text(
            state.master_value,
            &format!("{:+.1} dB", state.settings.effects.master_gain_db),
        );

        for band in 0..EQ_BANDS {
            let gain = state.settings.equalizer_db[band];
            // Vertical trackbar: 0 is top (+12 dB), 240 is bottom (-12 dB).
            let pos = ((12.0 - gain) * 10.0).round().clamp(0.0, 240.0) as isize;
            SendMessageW(state.eq_sliders[band], TBM_SETPOS, 1, pos);
            set_text(state.eq_values[band], &format!("{:+.1}", gain));
        }

        let preset_index = BUILT_IN_PRESETS
            .iter()
            .position(|preset| preset.name == state.settings.selected_preset)
            .unwrap_or(BUILT_IN_PRESETS.len());
        SendMessageW(state.preset_combo, CB_SETCURSEL, preset_index, 0);

        update_window_title(state);
        state.updating_controls = false;
    }

    unsafe fn update_window_title(state: &AppUiState) {
        let running = state.backend.is_engine_running();
        let title = format!(
            "RustySound — {} — Effects {} — {}",
            state.settings.selected_preset,
            if state.settings.effects.enabled {
                "ON"
            } else {
                "OFF"
            },
            if running { "Active" } else { "Stopped" }
        );
        set_text(state.hwnd, &title);
    }

    unsafe fn populate_devices(state: &mut AppUiState) {
        state.devices = state.backend.list_output_devices();
        SendMessageW(state.output_combo, CB_RESETCONTENT, 0, 0);

        if state.devices.is_empty() {
            let text = wide("(No physical output device found)");
            SendMessageW(state.output_combo, CB_ADDSTRING, 0, text.as_ptr() as LPARAM);
            SendMessageW(state.output_combo, CB_SETCURSEL, 0, 0);
            return;
        }

        let mut selected_idx = 0usize;
        for (idx, device) in state.devices.iter().enumerate() {
            let label = wide(&device.name);
            SendMessageW(
                state.output_combo,
                CB_ADDSTRING,
                0,
                label.as_ptr() as LPARAM,
            );
            if state.settings.output_device_id.as_deref() == Some(device.id.as_str()) {
                selected_idx = idx;
            }
        }
        SendMessageW(state.output_combo, CB_SETCURSEL, selected_idx, 0);
    }

    unsafe fn refresh_status(state: &mut AppUiState) {
        let status = state.backend.status();
        if status.status_text != state.last_status_text {
            set_text(state.status_label, &status.status_text);
            state.last_status_text = status.status_text;
        }
        if status.detail_text != state.last_detail_text {
            set_text(state.detail_label, &status.detail_text);
            state.last_detail_text = status.detail_text;
        }
        if status.routing_hint != state.last_hint_text {
            set_text(state.hint_label, &status.routing_hint);
            state.last_hint_text = status.routing_hint;
        }
        if state.last_running != Some(status.running) {
            set_text(
                state.start_stop_btn,
                if status.running {
                    "Stop Audio"
                } else {
                    "Start Audio"
                },
            );
            state.last_running = Some(status.running);
            update_window_title(state);
        }

        let meter = (status.peak_level.clamp(0.0, 1.0) * 1000.0).round() as usize;
        SendMessageW(state.peak_bar, PBM_SETPOS, meter, 0);
    }

    unsafe fn handle_command(state: &mut AppUiState, wparam: WPARAM) {
        let command_id = wparam & 0xffff;
        let notify = (wparam >> 16) & 0xffff;

        match command_id {
            ID_START_STOP => {
                if state.backend.is_engine_running() {
                    state.backend.stop_engine();
                } else {
                    let selected_id = state.settings.output_device_id.clone();
                    state.backend.apply_settings(&state.settings);
                    state.backend.start_engine(selected_id);
                }
                refresh_status(state);
            }
            ID_TOGGLE_EFFECTS => {
                state.settings.effects.enabled = !state.settings.effects.enabled;
                state.backend.apply_settings(&state.settings);
                save_settings(&state.settings);
                sync_controls_from_settings(state);
            }
            ID_PRESET_COMBO if notify == CBN_SELCHANGE as usize => {
                if state.updating_controls {
                    return;
                }
                let index = SendMessageW(state.preset_combo, CB_GETCURSEL, 0, 0) as isize;
                if index >= 0 && (index as usize) < BUILT_IN_PRESETS.len() {
                    let name = BUILT_IN_PRESETS[index as usize].name;
                    state.settings.apply_preset(name);
                    state.backend.apply_settings(&state.settings);
                    save_settings(&state.settings);
                    sync_controls_from_settings(state);
                }
            }
            ID_OUTPUT_COMBO if notify == CBN_SELCHANGE as usize => {
                let index = SendMessageW(state.output_combo, CB_GETCURSEL, 0, 0) as isize;
                if index >= 0 && (index as usize) < state.devices.len() {
                    let device = &state.devices[index as usize];
                    state.settings.output_device_id = Some(device.id.clone());
                    state.settings.output_device_name = Some(device.name.clone());
                    save_settings(&state.settings);
                    state.backend.set_output_device(Some(device.id.clone()));
                    refresh_status(state);
                }
            }
            ID_REFRESH_DEVICES => {
                populate_devices(state);
            }
            ID_RESET_EQ => {
                state.settings.equalizer_db = [0.0; EQ_BANDS];
                state.settings.selected_preset = "Custom".to_owned();
                state.backend.apply_settings(&state.settings);
                save_settings(&state.settings);
                sync_controls_from_settings(state);
            }
            ID_OPEN_SOUND_SETTINGS => {
                use windows_sys::Win32::UI::Shell::ShellExecuteW;
                let verb = wide("open");
                let target = wide("ms-settings:sound");
                ShellExecuteW(
                    state.hwnd,
                    verb.as_ptr(),
                    target.as_ptr(),
                    null(),
                    null(),
                    SW_SHOW,
                );
            }
            _ => {}
        }
    }

    unsafe fn handle_slider_scroll(state: &mut AppUiState, wparam: WPARAM, lparam: LPARAM) {
        if state.updating_controls {
            return;
        }
        let target = lparam as HWND;
        let scroll_code = (wparam & 0xffff) as u32;
        let mut changed = false;

        for i in 0..5 {
            if target == state.fx_sliders[i] {
                let pos = SendMessageW(target, TBM_GETPOS, 0, 0) as f32;
                let val = (pos / 10.0).clamp(0.0, 10.0);
                match i {
                    0 => state.settings.fx.clarity = val,
                    1 => state.settings.fx.ambience = val,
                    2 => state.settings.fx.surround = val,
                    3 => state.settings.fx.dynamic_boost = val,
                    4 => state.settings.fx.bass_boost = val,
                    _ => {}
                }
                set_text(state.fx_values[i], &format!("{val:.1}"));
                state.settings.selected_preset = "Custom".to_owned();
                changed = true;
            }
        }

        if target == state.master_slider {
            let pos = SendMessageW(target, TBM_GETPOS, 0, 0) as f32;
            let gain = ((pos - 120.0) / 10.0).clamp(-12.0, 12.0);
            state.settings.effects.master_gain_db = gain;
            set_text(state.master_value, &format!("{gain:+.1} dB"));
            state.settings.selected_preset = "Custom".to_owned();
            changed = true;
        }

        for band in 0..EQ_BANDS {
            if target == state.eq_sliders[band] {
                let pos = SendMessageW(target, TBM_GETPOS, 0, 0) as f32;
                let gain = (12.0 - pos / 10.0).clamp(-12.0, 12.0);
                state.settings.equalizer_db[band] = gain;
                set_text(state.eq_values[band], &format!("{gain:+.1}"));
                state.settings.selected_preset = "Custom".to_owned();
                changed = true;
            }
        }

        if changed {
            state.backend.apply_settings(&state.settings);
            state.updating_controls = true;
            SendMessageW(state.preset_combo, CB_SETCURSEL, BUILT_IN_PRESETS.len(), 0);
            state.updating_controls = false;
            if scroll_code == TB_ENDTRACK {
                save_settings(&state.settings);
                update_window_title(state);
            }
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_COMMAND => {
                UI_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            handle_command(state, wparam);
                        }
                    }
                });
                0
            }
            WM_HSCROLL | WM_VSCROLL => {
                UI_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            handle_slider_scroll(state, wparam, lparam);
                        }
                    }
                });
                0
            }
            WM_TIMER if wparam == TIMER_STATUS_ID => {
                UI_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            refresh_status(state);
                        }
                    }
                });
                0
            }
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as HDC;
                let ctrl = lparam as HWND;
                UI_STATE.with(|cell| {
                    if let Ok(guard) = cell.try_borrow() {
                        if let Some(state) = guard.as_ref() {
                            SetBkMode(hdc, TRANSPARENT as i32);
                            if ctrl == state.hint_label {
                                SetTextColor(hdc, ACCENT_COLOR);
                            } else if ctrl == state.detail_label {
                                SetTextColor(hdc, MUTED_TEXT_COLOR);
                            } else {
                                SetTextColor(hdc, TEXT_COLOR);
                            }
                            return state.bg_brush as LRESULT;
                        }
                    }
                    GetStockObject(WHITE_BRUSH) as LRESULT
                })
            }
            WM_CLOSE => {
                KillTimer(hwnd, TIMER_STATUS_ID);
                UI_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            save_settings(&state.settings);
                            state.backend.stop_engine();
                        }
                    }
                });
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
            WM_DESTROY => {
                UI_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(state) = guard.take() {
                            if !state.font_title.is_null() {
                                DeleteObject(state.font_title);
                            }
                            if !state.font_section.is_null() {
                                DeleteObject(state.font_section);
                            }
                            if !state.font_body.is_null() {
                                DeleteObject(state.font_body);
                            }
                            if !state.font_small.is_null() {
                                DeleteObject(state.font_small);
                            }
                            if !state.bg_brush.is_null() {
                                DeleteObject(state.bg_brush);
                            }
                        }
                    }
                });
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }

    #[derive(Clone, Copy)]
    struct RectPx {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    }

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> RectPx {
        RectPx { x, y, w, h }
    }

    struct UiBuilder {
        hwnd: HWND,
        instance: *mut core::ffi::c_void,
    }

    impl UiBuilder {
        unsafe fn label(
            &self,
            text: &str,
            r: RectPx,
            style: u32,
            font: HFONT,
        ) -> Result<HWND, String> {
            let cls = wide("STATIC");
            let txt = wide(text);
            let child = CreateWindowExW(
                0,
                cls.as_ptr(),
                txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                r.x,
                r.y,
                r.w,
                r.h,
                self.hwnd,
                null_mut(),
                self.instance,
                null_mut(),
            );
            if child.is_null() {
                return Err("CreateWindowExW failed for STATIC label".to_owned());
            }
            set_font(child, font);
            Ok(child)
        }

        unsafe fn button(
            &self,
            text: &str,
            id: usize,
            r: RectPx,
            font: HFONT,
        ) -> Result<HWND, String> {
            let cls = wide("BUTTON");
            let txt = wide(text);
            let child = CreateWindowExW(
                0,
                cls.as_ptr(),
                txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                r.x,
                r.y,
                r.w,
                r.h,
                self.hwnd,
                id as _,
                self.instance,
                null_mut(),
            );
            if child.is_null() {
                return Err("CreateWindowExW failed for BUTTON".to_owned());
            }
            set_font(child, font);
            Ok(child)
        }

        unsafe fn trackbar(
            &self,
            id: usize,
            r: RectPx,
            style: u32,
            max: u16,
            tic: usize,
        ) -> Result<HWND, String> {
            let cls = wide("msctls_trackbar32");
            let empty = wide("");
            let child = CreateWindowExW(
                0,
                cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                r.x,
                r.y,
                r.w,
                r.h,
                self.hwnd,
                id as _,
                self.instance,
                null_mut(),
            );
            if child.is_null() {
                return Err("CreateWindowExW failed for trackbar".to_owned());
            }
            SendMessageW(child, TBM_SETRANGE, 1, make_lparam(0, max));
            SendMessageW(child, TBM_SETTICFREQ, tic, 0);
            Ok(child)
        }
    }

    pub fn run(initial_settings: AppSettings, backend: Box<dyn UiBackend>) -> Result<(), String> {
        unsafe {
            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES | ICC_PROGRESS_CLASS,
            };
            InitCommonControlsEx(&icc);

            let instance = GetModuleHandleW(null());
            if instance.is_null() {
                return Err("GetModuleHandleW failed".to_owned());
            }

            let font_title = create_ui_font(-22, FW_BOLD as i32);
            let font_section = create_ui_font(-14, FW_SEMIBOLD as i32);
            let font_body = create_ui_font(-13, FW_NORMAL as i32);
            let font_small = create_ui_font(-12, FW_NORMAL as i32);
            let bg_brush = CreateSolidBrush(BG_COLOR);

            let class_name = wide("RustySoundMainWindow");
            let window_class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: bg_brush,
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };
            if RegisterClassW(&window_class) == 0 {
                return Err("RegisterClassW failed".to_owned());
            }

            let title = wide("RustySound");
            let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                840,
                590,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err("CreateWindowExW failed".to_owned());
            }

            let ui = UiBuilder { hwnd, instance };

            // Header
            ui.label("RustySound", rect(24, 16, 220, 30), SS_LEFT, font_title)?;
            let status_label =
                ui.label("Starting...", rect(24, 48, 520, 20), SS_LEFT, font_section)?;
            let detail_label = ui.label("", rect(24, 68, 780, 18), SS_LEFT, font_small)?;
            let hint_label = ui.label("", rect(24, 88, 600, 18), SS_LEFT, font_small)?;

            let start_stop_btn = ui.button(
                "Start Audio",
                ID_START_STOP,
                rect(570, 20, 115, 34),
                font_section,
            )?;
            let effects_btn = ui.button(
                "Effects: ON",
                ID_TOGGLE_EFFECTS,
                rect(695, 20, 115, 34),
                font_section,
            )?;

            ui.button(
                "Sound Settings",
                ID_OPEN_SOUND_SETTINGS,
                rect(695, 84, 115, 24),
                font_small,
            )?;

            // Output device + Preset row
            ui.label(
                "Output Device",
                rect(24, 118, 120, 18),
                SS_LEFT,
                font_section,
            )?;
            let combo_cls = wide("COMBOBOX");
            let empty = wide("");
            let output_combo = CreateWindowExW(
                0,
                combo_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                24,
                138,
                390,
                220,
                hwnd,
                ID_OUTPUT_COMBO as _,
                instance,
                null_mut(),
            );
            set_font(output_combo, font_body);
            ui.button(
                "Refresh",
                ID_REFRESH_DEVICES,
                rect(422, 137, 74, 26),
                font_small,
            )?;

            ui.label("Preset", rect(520, 118, 120, 18), SS_LEFT, font_section)?;
            let preset_combo = CreateWindowExW(
                0,
                combo_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                520,
                138,
                290,
                220,
                hwnd,
                ID_PRESET_COMBO as _,
                instance,
                null_mut(),
            );
            set_font(preset_combo, font_body);
            for preset in BUILT_IN_PRESETS {
                let name = wide(preset.name);
                SendMessageW(preset_combo, CB_ADDSTRING, 0, name.as_ptr() as LPARAM);
            }
            let custom_name = wide("Custom");
            SendMessageW(
                preset_combo,
                CB_ADDSTRING,
                0,
                custom_name.as_ptr() as LPARAM,
            );

            // Peak meter
            ui.label("Output Level", rect(24, 178, 95, 18), SS_LEFT, font_small)?;
            let progress_cls = wide("msctls_progress32");
            let peak_bar = CreateWindowExW(
                0,
                progress_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER,
                122,
                180,
                688,
                14,
                hwnd,
                null_mut(),
                instance,
                null_mut(),
            );
            SendMessageW(peak_bar, PBM_SETRANGE32, 0, 1000);

            // Left column: FxSound Effects + Master Gain
            ui.label(
                "FxSound Effects (original DfxDsp)",
                rect(24, 214, 320, 22),
                SS_LEFT,
                font_section,
            )?;

            let mut fx_sliders = [null_mut(); 5];
            let mut fx_values = [null_mut(); 5];
            for (i, label) in FX_LABELS.iter().enumerate() {
                let y = 248 + (i as i32) * 44;
                ui.label(label, rect(24, y + 4, 110, 20), SS_LEFT, font_body)?;
                fx_sliders[i] = ui.trackbar(
                    ID_FX_BASE + i,
                    rect(136, y, 175, 28),
                    TBS_HORZ | TBS_AUTOTICKS,
                    100,
                    10,
                )?;
                fx_values[i] = ui.label("0.0", rect(316, y + 4, 48, 20), SS_RIGHT, font_body)?;
            }

            let master_y = 478;
            ui.label(
                "Master Gain",
                rect(24, master_y + 4, 110, 20),
                SS_LEFT,
                font_section,
            )?;
            let master_slider = ui.trackbar(
                ID_MASTER_GAIN,
                rect(136, master_y, 175, 28),
                TBS_HORZ | TBS_AUTOTICKS,
                240,
                30,
            )?;
            let master_value = ui.label(
                "+0.0 dB",
                rect(314, master_y + 4, 58, 20),
                SS_RIGHT,
                font_body,
            )?;

            // Right column: 10-band Graphic EQ
            ui.label(
                "10-Band Equalizer (dB)",
                rect(396, 214, 250, 22),
                SS_LEFT,
                font_section,
            )?;
            ui.button("Reset EQ", ID_RESET_EQ, rect(722, 210, 88, 26), font_small)?;

            let mut eq_sliders = [null_mut(); EQ_BANDS];
            let mut eq_values = [null_mut(); EQ_BANDS];
            for band in 0..EQ_BANDS {
                let x = 396 + (band as i32) * 42;
                eq_values[band] =
                    ui.label("+0.0", rect(x - 4, 246, 44, 18), SS_CENTER, font_small)?;
                eq_sliders[band] = ui.trackbar(
                    ID_EQ_BASE + band,
                    rect(x + 2, 268, 32, 220),
                    TBS_VERT | TBS_AUTOTICKS,
                    240,
                    60,
                )?;
                ui.label(
                    EQ_BAND_LABELS[band],
                    rect(x - 4, 494, 46, 18),
                    SS_CENTER,
                    font_small,
                )?;
            }

            // Footer
            ui.label(
                "RustySound native Win32 shell • Settings saved automatically to %APPDATA%\\RustySound\\settings.ini",
                rect(24, 528, 780, 18),
                SS_LEFT,
                font_small,
            )?;

            let mut state = AppUiState {
                settings: initial_settings,
                backend,
                devices: Vec::new(),
                hwnd,
                status_label,
                detail_label,
                hint_label,
                start_stop_btn,
                effects_btn,
                preset_combo,
                output_combo,
                peak_bar,
                fx_sliders,
                fx_values,
                master_slider,
                master_value,
                eq_sliders,
                eq_values,
                updating_controls: false,
                font_title,
                font_section,
                font_body,
                font_small,
                bg_brush,
                last_status_text: String::new(),
                last_detail_text: String::new(),
                last_hint_text: String::new(),
                last_running: None,
            };

            populate_devices(&mut state);
            sync_controls_from_settings(&mut state);
            refresh_status(&mut state);

            UI_STATE.with(|cell| {
                *cell.borrow_mut() = Some(state);
            });

            SetTimer(hwnd, TIMER_STATUS_ID, 100, None);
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
}

/// Start the native Windows control window wired to the supplied backend.
#[cfg(windows)]
pub fn run_native_window(
    initial_settings: rustysound_core::AppSettings,
    backend: Box<dyn UiBackend>,
) -> Result<(), String> {
    win32_ui::run(initial_settings, backend)
}

/// The native Win32 window is unavailable on non-Windows targets.
#[cfg(not(windows))]
pub fn run_native_window(
    _initial_settings: rustysound_core::AppSettings,
    _backend: Box<dyn UiBackend>,
) -> Result<(), String> {
    Err("RustySound's native UI is supported only on Windows".to_owned())
}
