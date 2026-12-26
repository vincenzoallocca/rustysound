//! Main window: native Win32 controls (keyboard and screen readers keep working)
//! with custom-drawn sliders and buttons.

use crate::paint::{
    buffered, fill, fill_round, ACCENT, ACCENT_HOT, BACKGROUND, CARD, CONTROL, CONTROL_HOT,
    DISABLED, MUTED, TEXT,
};
use crate::{UiBackend, UiDeviceItem};
use rustysound_core::{AppSettings, SettingsStore, BUILT_IN_PRESETS, EQ_BANDS};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, DeleteObject, DrawTextW, EndPaint, GetStockObject, GetSysColor,
    InvalidateRect, PtInRect, RedrawWindow, SelectObject, SetBkColor, SetBkMode, SetDCBrushColor,
    SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_GRAYTEXT, COLOR_HIGHLIGHT,
    COLOR_WINDOW, DC_BRUSH, DEFAULT_CHARSET, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_NORMAL,
    FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE,
    RDW_INVALIDATE, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, Sleep};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::{
    GetComboBoxInfo, InitCommonControlsEx, SetWindowTheme, CDDS_PREPAINT, CDIS_FOCUS, CDIS_HOT,
    CDIS_SELECTED, CDRF_SKIPDEFAULT, COMBOBOXINFO, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX, NMCUSTOMDRAW, NMHDR, NM_CUSTOMDRAW, TBM_GETCHANNELRECT, TBM_GETTHUMBRECT,
    TBM_SETPAGESIZE, TBM_SETPOS, TBM_SETRANGEMAX, TBM_SETTHUMBLENGTH, TBS_BOTH, TBS_FIXEDLENGTH,
    TBS_HORZ, TBS_NOTICKS, TBS_REVERSED, TBS_VERT, TB_ENDTRACK,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_DELETE};
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, SetWindowSubclass, ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ID_START_STOP: usize = 1001;
const ID_EFFECTS: usize = 1002;
const ID_PRESET: usize = 1003;
const ID_OUTPUT: usize = 1004;
const ID_REFRESH: usize = 1005;
const ID_RESET_EQ: usize = 1006;
const ID_SOUND_SETTINGS: usize = 1007;
const ID_FX: usize = 1100; // 1100..=1104
const ID_MASTER_GAIN: usize = 1110;
const ID_EQ: usize = 1200; // 1200..=1209

// Static labels carry their colors in the control ID.
const LABEL: usize = 1;
const LABEL_MUTED: usize = 2;
const LABEL_ACCENT: usize = 4;
const LABEL_ON_CARD: usize = 8;

const CLASS_NAME: *const u16 = w!("RustySoundMainWindow");
const WM_TRAY: u32 = WM_APP + 1;
const WM_ACTIVATE_WINDOW: u32 = WM_APP + 2;
const MENU_OPEN: i32 = 1;
const MENU_EFFECTS: i32 = 2;
const MENU_EXIT: i32 = 3;

const TIMER_STATUS: usize = 1;
const TIMER_INTERVAL_MS: u32 = 50;
const TBM_GETPOS: u32 = WM_USER; // Not exported by windows-sys.
const SS_RIGHT: u32 = 0x0002;
const SS_CENTER: u32 = 0x0001;
const SS_NOPREFIX: u32 = 0x0080;
const SS_ENDELLIPSIS: u32 = 0x4000;

const FX_LABELS: [&str; 5] = [
    "Clarity",
    "Ambience",
    "Surround",
    "Dynamic boost",
    "Bass boost",
];

// Layout in 96-DPI pixels.
const CLIENT_WIDTH: i32 = 880;
const CLIENT_HEIGHT: i32 = 528;
const EFFECTS_CARD: RECT = rect(24, 156, 340, 288);
const EQ_CARD: RECT = rect(380, 156, 476, 288);
const SEPARATOR: RECT = rect(44, 390, 300, 1);
const METER: RECT = rect(72, 464, 784, 6);

const fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

/// Everything painting needs. Kept apart from `State` because Windows repaints
/// controls synchronously while a handler still holds the state borrowed.
#[derive(Clone, Copy)]
struct View {
    dpi: i32,
    running: bool,
    effects_on: bool,
    /// Sound does not reach the app until the user fixes the Windows output.
    needs_routing: bool,
    high_contrast: bool,
    meter: f32,
    /// Control to focus again when the window is reactivated.
    focus: HWND,
}

impl View {
    fn px(self, value: i32) -> i32 {
        (value * self.dpi + 48) / 96
    }

    fn rect(self, r: RECT) -> RECT {
        RECT {
            left: self.px(r.left),
            top: self.px(r.top),
            right: self.px(r.right),
            bottom: self.px(r.bottom),
        }
    }
}

#[derive(Clone, Copy)]
enum Font {
    Title,
    Section,
    Body,
    Small,
}

struct State {
    settings: AppSettings,
    backend: Box<dyn UiBackend>,
    devices: Vec<UiDeviceItem>,
    hwnd: HWND,
    controls: Vec<(HWND, RECT, Font)>,
    fonts: [HFONT; 4],
    status: HWND,
    detail: HWND,
    hint: HWND,
    start_stop: HWND,
    effects: HWND,
    preset: HWND,
    output: HWND,
    reset: HWND,
    sound_settings: HWND,
    fx: [(HWND, HWND); 5],
    master: (HWND, HWND),
    eq: [(HWND, HWND); EQ_BANDS],
    eq_names: [HWND; EQ_BANDS],
    shown: [String; 3],
    /// Curve and preset name to bring back after "Reset".
    before_reset: Option<([f32; EQ_BANDS], String)>,
    /// The user's own mix, kept while they try the built-in presets.
    custom: Option<AppSettings>,
    clipped_at: Option<Instant>,
}

thread_local! {
    /// Wheel movement too small to act on yet (precision touchpads).
    static WHEEL: Cell<isize> = const { Cell::new(0) };
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static VIEW: Cell<View> = const {
        Cell::new(View {
            dpi: 96,
            running: false,
            effects_on: true,
            needs_routing: false,
            high_contrast: false,
            meter: 0.0,
            focus: null_mut(),
        })
    };
}

/// Run `f` unless a handler further up the stack already owns the state.
fn with_state(f: impl FnOnce(&mut State)) {
    STATE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                f(state);
            }
        }
    });
}

fn update_view(f: impl FnOnce(&mut View)) {
    let mut view = VIEW.get();
    f(&mut view);
    VIEW.set(view);
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

unsafe fn set_text(hwnd: HWND, text: &str) {
    SetWindowTextW(hwnd, wide(text).as_ptr());
}

impl State {
    unsafe fn add(
        &mut self,
        class: *const u16,
        text: &str,
        style: u32,
        id: usize,
        bounds: RECT,
        font: Font,
    ) -> Result<HWND, String> {
        let hwnd = CreateWindowExW(
            0,
            class,
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            self.hwnd,
            id as _,
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return Err(format!("could not create control {id} ({text})"));
        }
        self.controls.push((hwnd, bounds, font));
        Ok(hwnd)
    }

    unsafe fn label(
        &mut self,
        text: &str,
        colors: usize,
        style: u32,
        bounds: RECT,
        font: Font,
    ) -> Result<HWND, String> {
        self.add(
            w!("STATIC"),
            text,
            SS_NOPREFIX | style,
            colors,
            bounds,
            font,
        )
    }

    unsafe fn button(
        &mut self,
        text: &str,
        style: i32,
        id: usize,
        bounds: RECT,
    ) -> Result<HWND, String> {
        let style = WS_TABSTOP | style as u32;
        self.add(w!("BUTTON"), text, style, id, bounds, Font::Body)
    }

    unsafe fn slider(
        &mut self,
        id: usize,
        style: u32,
        max: isize,
        bounds: RECT,
    ) -> Result<HWND, String> {
        let style = WS_TABSTOP | TBS_NOTICKS | TBS_BOTH | TBS_FIXEDLENGTH | style;
        let hwnd = self.add(w!("msctls_trackbar32"), "", style, id, bounds, Font::Body)?;
        SendMessageW(hwnd, TBM_SETRANGEMAX, 0, max);
        SendMessageW(hwnd, TBM_SETPAGESIZE, 0, 10);
        // The trackbar class does not ask for double-clicks by itself.
        let class_style = GetClassLongPtrW(hwnd, GCL_STYLE);
        SetClassLongPtrW(hwnd, GCL_STYLE, class_style as isize | CS_DBLCLKS as isize);
        SetWindowSubclass(hwnd, Some(slider_proc), 0, id);
        Ok(hwnd)
    }

    unsafe fn combo(&mut self, id: usize, bounds: RECT) -> Result<HWND, String> {
        let style = WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32;
        let hwnd = self.add(w!("COMBOBOX"), "", style, id, bounds, Font::Body)?;
        Ok(hwnd)
    }

    unsafe fn build(&mut self) -> Result<(), String> {
        const LEFT: u32 = 0;
        const MUTED_CARD: usize = LABEL_MUTED | LABEL_ON_CARD;
        const TEXT_CARD: usize = LABEL | LABEL_ON_CARD;

        self.label(
            "RustySound",
            LABEL,
            LEFT,
            rect(24, 16, 300, 32),
            Font::Title,
        )?;
        let ellipsis = SS_ENDELLIPSIS;
        self.status = self.label("", LABEL_MUTED, ellipsis, rect(24, 50, 560, 20), Font::Body)?;
        let toggle = BS_AUTOCHECKBOX | BS_PUSHLIKE;
        self.effects = self.button("Effects", toggle, ID_EFFECTS, rect(612, 22, 116, 36))?;
        self.start_stop = self.button(
            "Start",
            BS_PUSHBUTTON,
            ID_START_STOP,
            rect(740, 22, 116, 36),
        )?;

        self.label(
            "Preset",
            LABEL_MUTED,
            LEFT,
            rect(24, 88, 200, 18),
            Font::Small,
        )?;
        self.preset = self.combo(ID_PRESET, rect(24, 108, 340, 240))?;
        for preset in &BUILT_IN_PRESETS {
            let name = wide(preset.name);
            SendMessageW(self.preset, CB_ADDSTRING, 0, name.as_ptr() as LPARAM);
        }
        self.label(
            "Output",
            LABEL_MUTED,
            LEFT,
            rect(380, 88, 200, 18),
            Font::Small,
        )?;
        self.output = self.combo(ID_OUTPUT, rect(380, 108, 380, 240))?;
        self.button("Refresh", BS_PUSHBUTTON, ID_REFRESH, rect(768, 108, 88, 30))?;

        // A label created right before a slider is its accessible name.
        self.label(
            "Effects",
            TEXT_CARD,
            LEFT,
            rect(44, 170, 200, 22),
            Font::Section,
        )?;
        for (i, name) in FX_LABELS.into_iter().enumerate() {
            let y = 204 + i as i32 * 36;
            self.fx[i] = self.effect_row(name, ID_FX + i, 100, y)?;
        }
        self.master = self.effect_row("Master gain", ID_MASTER_GAIN, 240, 400)?;

        self.label(
            "Equalizer",
            TEXT_CARD,
            LEFT,
            rect(400, 170, 200, 22),
            Font::Section,
        )?;
        for band in 0..EQ_BANDS {
            let x = 398 + band as i32 * 44;
            self.eq_names[band] =
                self.label("", MUTED_CARD, SS_CENTER, rect(x, 412, 44, 18), Font::Small)?;
            self.eq[band] = (
                self.slider(
                    ID_EQ + band,
                    TBS_VERT | TBS_REVERSED,
                    240,
                    rect(x, 226, 44, 180),
                )?,
                self.label("", TEXT_CARD, SS_CENTER, rect(x, 204, 44, 18), Font::Small)?,
            );
        }
        self.reset = self.button("Reset", BS_PUSHBUTTON, ID_RESET_EQ, rect(768, 168, 72, 28))?;

        self.label(
            "Level",
            LABEL_MUTED,
            LEFT,
            rect(24, 458, 44, 18),
            Font::Small,
        )?;
        self.detail = self.label(
            "",
            LABEL_MUTED,
            ellipsis,
            rect(24, 482, 700, 18),
            Font::Small,
        )?;
        self.hint = self.label(
            "",
            LABEL_ACCENT,
            ellipsis,
            rect(24, 502, 700, 18),
            Font::Small,
        )?;
        self.sound_settings = self.button(
            "Sound settings",
            BS_PUSHBUTTON,
            ID_SOUND_SETTINGS,
            rect(740, 484, 116, 30),
        )?;
        Ok(())
    }

    unsafe fn effect_row(
        &mut self,
        name: &str,
        id: usize,
        max: isize,
        y: i32,
    ) -> Result<(HWND, HWND), String> {
        let colors = LABEL | LABEL_ON_CARD;
        self.label(name, colors, 0, rect(44, y + 4, 100, 20), Font::Body)?;
        Ok((
            self.slider(id, TBS_HORZ, max, rect(144, y, 148, 28))?,
            self.label("", colors, SS_RIGHT, rect(292, y + 4, 56, 20), Font::Body)?,
        ))
    }

    /// Place every control and recreate the fonts for the current DPI.
    unsafe fn layout(&mut self) {
        let view = VIEW.get();
        let fonts = [
            (24, FW_SEMIBOLD),
            (15, FW_SEMIBOLD),
            (14, FW_NORMAL),
            (12, FW_NORMAL),
        ]
        .map(|(size, weight)| {
            CreateFontW(
                -view.px(size),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe UI"),
            )
        });
        for &(hwnd, bounds, font) in &self.controls {
            let r = view.rect(bounds);
            SendMessageW(hwnd, WM_SETFONT, fonts[font as usize] as WPARAM, 0);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        for combo in [self.preset, self.output] {
            SendMessageW(combo, CB_SETITEMHEIGHT, usize::MAX, view.px(24) as LPARAM);
            SendMessageW(combo, CB_SETITEMHEIGHT, 0, view.px(24) as LPARAM);
        }
        for (slider, _) in self.fx.iter().chain(&self.eq).chain(Some(&self.master)) {
            SendMessageW(*slider, TBM_SETTHUMBLENGTH, view.px(18) as WPARAM, 0);
        }
        for font in std::mem::replace(&mut self.fonts, fonts) {
            DeleteObject(font);
        }
        InvalidateRect(self.hwnd, null(), 0);
    }

    fn save(&self) {
        if let Some(path) = SettingsStore::default_path() {
            let _ = SettingsStore::new(path).save(&self.settings);
        }
    }

    /// Send changed settings to the DSP, store them and refresh every control.
    unsafe fn commit(&mut self) {
        self.backend.apply_settings(&self.settings);
        self.save();
        self.show_settings();
        self.update_tray(NIM_MODIFY);
    }

    unsafe fn update_tray(&self, action: u32) {
        let mut icon: NOTIFYICONDATAW = std::mem::zeroed();
        icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        icon.hWnd = self.hwnd;
        icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        icon.uCallbackMessage = WM_TRAY;
        icon.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as _);
        let effects = if self.settings.effects.enabled {
            "on"
        } else {
            "off"
        };
        let tip = format!(
            "RustySound: {}, effects {effects}",
            self.settings.selected_preset
        );
        // Leaves room for the terminating zero.
        for (slot, unit) in icon.szTip[..127].iter_mut().zip(tip.encode_utf16()) {
            *slot = unit;
        }
        Shell_NotifyIconW(action, &icon);
    }

    unsafe fn toggle_effects(&mut self) {
        self.settings.effects.enabled = !self.settings.effects.enabled;
        self.commit();
    }

    unsafe fn show_settings(&mut self) {
        let settings = &self.settings;
        SendMessageW(
            self.effects,
            BM_SETCHECK,
            settings.effects.enabled as WPARAM,
            0,
        );
        set_text(
            self.effects,
            if settings.effects.enabled {
                "Effects on"
            } else {
                "Effects off"
            },
        );
        update_view(|view| view.effects_on = settings.effects.enabled);

        for ((slider, label), value) in self.fx.into_iter().zip(settings.fx.as_array()) {
            SendMessageW(slider, TBM_SETPOS, 1, (value * 10.0).round() as LPARAM);
            set_text(label, &format!("{value:.1}"));
        }
        let gain = settings.effects.master_gain_db;
        let position = ((gain + 12.0) * 10.0).round() as LPARAM;
        SendMessageW(self.master.0, TBM_SETPOS, 1, position);
        set_text(self.master.1, &format!("{gain:+.1} dB"));
        for ((slider, label), gain) in self.eq.into_iter().zip(settings.equalizer_db) {
            // Position 0 of a vertical slider is the top (+12 dB).
            SendMessageW(
                slider,
                TBM_SETPOS,
                1,
                ((12.0 - gain) * 10.0).round() as LPARAM,
            );
            set_text(label, &format!("{gain:+.1}"));
        }
        for (label, hz) in self.eq_names.into_iter().zip(settings.equalizer_hz) {
            let text = match hz {
                ..1_000.0 => format!("{} Hz", hz.round()),
                ..10_000.0 => format!("{:.1} kHz", hz / 1_000.0),
                _ => format!("{:.0} kHz", hz / 1_000.0),
            };
            set_text(label, &text);
        }
        let preset = BUILT_IN_PRESETS
            .iter()
            .position(|preset| preset.name == settings.selected_preset)
            .unwrap_or(BUILT_IN_PRESETS.len());
        self.select_preset(preset);
        set_text(
            self.reset,
            if self.before_reset.is_some() {
                "Undo"
            } else {
                "Reset"
            },
        );
        // The slider fill color also depends on the effects switch.
        for (slider, _) in self.fx.iter().chain(&self.eq).chain(Some(&self.master)) {
            InvalidateRect(*slider, null(), 0);
        }
    }

    /// "Custom" joins the list once there is a custom mix to go back to.
    unsafe fn select_preset(&self, index: usize) {
        if index as isize >= SendMessageW(self.preset, CB_GETCOUNT, 0, 0) {
            SendMessageW(self.preset, CB_ADDSTRING, 0, w!("Custom") as LPARAM);
        }
        SendMessageW(self.preset, CB_SETCURSEL, index, 0);
    }

    unsafe fn apply_theme(&self) {
        let high_contrast = VIEW.get().high_contrast;
        for combo in [self.preset, self.output] {
            let mut info: COMBOBOXINFO = std::mem::zeroed();
            info.cbSize = size_of::<COMBOBOXINFO>() as u32;
            GetComboBoxInfo(combo, &mut info);
            let (field, list) = if high_contrast {
                (null(), null())
            } else {
                (w!("DarkMode_CFD"), w!("DarkMode_Explorer"))
            };
            SetWindowTheme(combo, field, null());
            SetWindowTheme(info.hwndList, list, null());
        }
        const DEFAULT_COLOR: u32 = 0xFFFF_FFFF;
        let caption = if high_contrast {
            DEFAULT_COLOR
        } else {
            BACKGROUND
        };
        // Older Windows versions reject what they do not know, which is harmless.
        for (attribute, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!high_contrast)),
            (DWMWA_CAPTION_COLOR, caption),
        ] {
            DwmSetWindowAttribute(self.hwnd, attribute as u32, &raw const value as _, 4);
        }
        let flags = RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN;
        RedrawWindow(self.hwnd, null(), null_mut(), flags);
    }

    /// Make screen readers say "+3.0 dB" instead of a raw slider position.
    unsafe fn describe_sliders(&self) -> windows::core::Result<()> {
        use windows::core::HSTRING;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoIncrementMTAUsage, CLSCTX_INPROC_SERVER,
        };
        use windows::Win32::UI::Accessibility::{
            CAccPropServices, IAccPropServices, PROPID_ACC_VALUEMAP,
        };
        // Joins the multithreaded apartment that device enumeration also uses.
        CoIncrementMTAUsage()?;
        let services: IAccPropServices =
            CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER)?;
        let map = |max: i32, text: &dyn Fn(f32) -> String| {
            let mut map = "A:0".to_owned();
            for position in 0..=max {
                map += &format!(":{position}:{}", text(position as f32 / 10.0));
            }
            HSTRING::from(map + ":")
        };
        let effect = map(100, &|value| format!("{value:.1}"));
        let gain = map(240, &|value| format!("{:+.1} dB", value - 12.0));
        let band = map(240, &|value| format!("{:+.1} dB", 12.0 - value));
        let sliders = (self.fx.iter().map(|(slider, _)| (slider, &effect)))
            .chain(Some((&self.master.0, &gain)))
            .chain(self.eq.iter().map(|(slider, _)| (slider, &band)));
        for (slider, map) in sliders {
            let hwnd = windows::Win32::Foundation::HWND(*slider);
            services.SetHwndPropStr(hwnd, OBJID_CLIENT as u32, 0, PROPID_ACC_VALUEMAP, map)?;
        }
        Ok(())
    }

    unsafe fn list_devices(&mut self) {
        self.devices = self.backend.list_output_devices();
        SendMessageW(self.output, CB_RESETCONTENT, 0, 0);
        for device in &self.devices {
            let name = wide(&device.name);
            SendMessageW(self.output, CB_ADDSTRING, 0, name.as_ptr() as LPARAM);
        }
        if self.devices.is_empty() {
            let text = w!("No output device found");
            SendMessageW(self.output, CB_ADDSTRING, 0, text as LPARAM);
        }
        let selected = self
            .devices
            .iter()
            .position(|device| Some(&device.id) == self.settings.output_device_id.as_ref())
            // Same fallback as the audio engine: Windows default, then the first one.
            .or_else(|| self.devices.iter().position(|device| device.is_default))
            .unwrap_or(0);
        SendMessageW(self.output, CB_SETCURSEL, selected, 0);
    }

    unsafe fn show_status(&mut self) {
        let mut status = self.backend.status();
        if status.peak_level > 1.0 {
            self.clipped_at = Some(Instant::now());
        }
        let clipping = self
            .clipped_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        let needs_routing = !status.routing_hint.is_empty();
        if clipping && !needs_routing {
            status.routing_hint = "Too loud: lower Master gain to avoid distortion.".to_owned();
        }
        let texts = [status.status_text, status.detail_text, status.routing_hint];
        for ((label, text), shown) in [self.status, self.detail, self.hint]
            .into_iter()
            .zip(texts)
            .zip(&mut self.shown)
        {
            if text != *shown {
                set_text(label, &text);
                *shown = text;
            }
        }

        let previous = VIEW.get();
        // Map -60..0 dBFS to the bar, closer to perceived loudness than raw peak.
        let level = 20.0 * status.peak_level.max(1.0e-6).log10();
        let meter = (level / 60.0 + 1.0).clamp(0.0, 1.0);
        update_view(|view| {
            view.running = status.running;
            view.needs_routing = needs_routing;
            view.meter = meter;
        });
        if previous.running != status.running {
            InvalidateRect(self.effects, null(), 0);
            set_text(
                self.start_stop,
                if status.running { "Stop" } else { "Start" },
            );
        }
        if previous.needs_routing != needs_routing {
            InvalidateRect(self.sound_settings, null(), 0);
        }
        if previous.meter != meter {
            InvalidateRect(self.hwnd, &previous.rect(METER), 0);
        }
    }

    unsafe fn command(&mut self, id: usize, notification: u32) {
        match id {
            ID_START_STOP => {
                if self.backend.is_engine_running() {
                    self.backend.stop_engine();
                } else {
                    self.backend.apply_settings(&self.settings);
                    self.backend
                        .start_engine(self.settings.output_device_id.clone());
                }
                self.show_status();
            }
            ID_EFFECTS => self.toggle_effects(),
            ID_PRESET if notification == CBN_SELCHANGE => {
                let index = SendMessageW(self.preset, CB_GETCURSEL, 0, 0) as usize;
                let is_custom = !BUILT_IN_PRESETS
                    .iter()
                    .any(|preset| preset.name == self.settings.selected_preset);
                if let Some(preset) = BUILT_IN_PRESETS.get(index) {
                    if is_custom {
                        self.custom = Some(self.settings.clone());
                    }
                    self.settings.apply_preset(preset.name);
                } else if let (false, Some(custom)) = (is_custom, &self.custom) {
                    self.settings.fx = custom.fx;
                    self.settings.equalizer_hz = custom.equalizer_hz;
                    self.settings.equalizer_db = custom.equalizer_db;
                    self.settings.selected_preset = custom.selected_preset.clone();
                }
                self.before_reset = None;
                self.commit();
            }
            ID_OUTPUT if notification == CBN_SELCHANGE => {
                let index = SendMessageW(self.output, CB_GETCURSEL, 0, 0) as usize;
                if let Some(device) = self.devices.get(index) {
                    self.settings.output_device_id = Some(device.id.clone());
                    self.settings.output_device_name = Some(device.name.clone());
                    self.backend.set_output_device(Some(device.id.clone()));
                    self.save();
                    self.show_status();
                }
            }
            ID_REFRESH => self.list_devices(),
            ID_RESET_EQ => {
                let flat = [0.0; EQ_BANDS];
                let settings = &mut self.settings;
                if let Some((curve, preset)) = self.before_reset.take() {
                    settings.equalizer_db = curve;
                    settings.selected_preset = preset;
                } else if settings.equalizer_db != flat {
                    let curve = std::mem::replace(&mut settings.equalizer_db, flat);
                    let custom = "Custom".to_owned();
                    let preset = std::mem::replace(&mut settings.selected_preset, custom);
                    self.before_reset = Some((curve, preset));
                }
                self.commit();
            }
            _ => {}
        }
    }

    unsafe fn slider_moved(&mut self, slider: HWND, scroll_code: u32) {
        let id = GetDlgCtrlID(slider) as usize;
        let position = SendMessageW(slider, TBM_GETPOS, 0, 0) as f32 / 10.0;
        let settings = &mut self.settings;
        let (target, value) = match id {
            ID_MASTER_GAIN => (&mut settings.effects.master_gain_db, position - 12.0),
            ID_EQ.. => (&mut settings.equalizer_db[id - ID_EQ], 12.0 - position),
            _ => {
                let fx = &mut settings.fx;
                let target = match id - ID_FX {
                    0 => &mut fx.clarity,
                    1 => &mut fx.ambience,
                    2 => &mut fx.surround,
                    3 => &mut fx.dynamic_boost,
                    _ => &mut fx.bass_boost,
                };
                (target, position)
            }
        };
        // A plain click ends with TB_ENDTRACK too, and presets hold finer values than the
        // slider shows; only a real change makes it "Custom".
        if (*target * 10.0).round() != (value * 10.0).round() {
            *target = value;
            if id != ID_MASTER_GAIN {
                settings.selected_preset = "Custom".to_owned();
            }
            if self.before_reset.take().is_some() {
                set_text(self.reset, "Reset");
            }
            // Windows only repaints around the thumb, but the filled part changes too.
            InvalidateRect(slider, null(), 0);
            self.backend.apply_settings(&self.settings);
            if id != ID_MASTER_GAIN {
                self.select_preset(BUILT_IN_PRESETS.len());
            }
            match id {
                ID_MASTER_GAIN => set_text(self.master.1, &format!("{value:+.1} dB")),
                ID_EQ.. => set_text(self.eq[id - ID_EQ].1, &format!("{value:+.1}")),
                _ => set_text(self.fx[id - ID_FX].1, &format!("{value:.1}")),
            }
        }
        if scroll_code == TB_ENDTRACK {
            self.save();
            self.update_tray(NIM_MODIFY);
        }
    }
}

/// Slider extras: click anywhere on the track to jump there, wheel to nudge, and
/// double-click, Ctrl+click or Delete to go back to neutral.
unsafe extern "system" fn slider_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _subclass: usize,
    id: usize,
) -> LRESULT {
    const MK_CONTROL: usize = 0x0008;
    let vertical = id >= ID_EQ;
    let (neutral, max) = if id < ID_MASTER_GAIN {
        (0, 100)
    } else {
        (120, 240)
    };
    let move_to = |position: isize| {
        SendMessageW(hwnd, TBM_SETPOS, 1, position.clamp(0, max));
        let end = TB_ENDTRACK as WPARAM;
        SendMessageW(GetParent(hwnd), WM_HSCROLL, end, hwnd as LPARAM);
    };
    match message {
        WM_LBUTTONDBLCLK => move_to(neutral),
        WM_LBUTTONDOWN if wparam & MK_CONTROL != 0 => move_to(neutral),
        WM_KEYDOWN if wparam == VK_DELETE as WPARAM => move_to(neutral),
        WM_MOUSEWHEEL => {
            let delta = WHEEL.get() + (wparam >> 16) as i16 as isize;
            let steps = delta / 24; // 0.5 per notch of 120
            WHEEL.set(delta % 24);
            if steps != 0 {
                let position = SendMessageW(hwnd, TBM_GETPOS, 0, 0);
                move_to(position + if vertical { -steps } else { steps });
            }
        }
        WM_LBUTTONDOWN => {
            let point = POINT {
                x: lparam as i16 as i32,
                y: (lparam >> 16) as i16 as i32,
            };
            let mut thumb = rect(0, 0, 0, 0);
            let mut channel = thumb;
            SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, &raw mut thumb as LPARAM);
            SendMessageW(hwnd, TBM_GETCHANNELRECT, 0, &raw mut channel as LPARAM);
            if PtInRect(&thumb, point) == 0 {
                let (along, size) = if vertical {
                    (point.y, thumb.bottom - thumb.top)
                } else {
                    (point.x, thumb.right - thumb.left)
                };
                let travel = (channel.right - channel.left - size).max(1);
                let offset = (along - channel.left - size / 2).clamp(0, travel);
                let target = (offset as isize * max + travel as isize / 2) / travel as isize;
                SendMessageW(hwnd, TBM_SETPOS, 1, target);
            }
            // The thumb is under the pointer now, so this starts an ordinary drag.
            return DefSubclassProc(hwnd, message, wparam, lparam);
        }
        _ => return DefSubclassProc(hwnd, message, wparam, lparam),
    }
    0
}

/// True when `hwnd` has the focus and the user is navigating by keyboard.
unsafe fn shows_focus(hwnd: HWND) -> bool {
    GetFocus() == hwnd && SendMessageW(hwnd, WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0
}

unsafe fn draw_slider(hdc: HDC, hwnd: HWND, id: usize) {
    let view = VIEW.get();
    let vertical = id >= ID_EQ;
    let mut client = rect(0, 0, 0, 0);
    let mut channel = client;
    let mut thumb = client;
    GetClientRect(hwnd, &mut client);
    // For vertical sliders the channel comes back transposed: left/right run along it.
    SendMessageW(hwnd, TBM_GETCHANNELRECT, 0, &raw mut channel as LPARAM);
    SendMessageW(hwnd, TBM_GETTHUMBRECT, 0, &raw mut thumb as LPARAM);
    let center = if vertical {
        (thumb.top + thumb.bottom) / 2
    } else {
        (thumb.left + thumb.right) / 2
    };
    let middle = (channel.left + channel.right) / 2;
    let across = if vertical {
        client.right
    } else {
        client.bottom
    } / 2;
    // Rectangle from `from` to `to` along the slider, `half` pixels to each side.
    let bar = |from: i32, to: i32, half: i32| {
        if vertical {
            rect(across - half, from, half * 2, to - from)
        } else {
            rect(from, across - half, to - from, half * 2)
        }
    };

    buffered(hdc, client, |hdc| {
        fill(hdc, client, CARD);
        if vertical {
            // Adjacent sliders join these into one 0 dB guide line.
            fill(hdc, rect(0, middle, client.right, 1), CONTROL);
        }
        let half = view.px(2);
        fill_round(
            hdc,
            bar(channel.left, channel.right, half),
            half,
            CONTROL_HOT,
        );
        let color = if view.effects_on { ACCENT } else { DISABLED };
        let origin = if vertical || id == ID_MASTER_GAIN {
            middle
        } else {
            channel.left
        };
        let filled = bar(origin.min(center), origin.max(center), half);
        fill_round(hdc, filled, half, color);

        let knob = |radius: i32, color| {
            fill_round(
                hdc,
                bar(center - radius, center + radius, radius),
                radius,
                color,
            );
        };
        if shows_focus(hwnd) {
            knob(view.px(10), ACCENT_HOT);
            knob(view.px(8), CARD);
        }
        knob(view.px(7), if view.effects_on { TEXT } else { MUTED });
    });
}

unsafe fn draw_button(draw: &NMCUSTOMDRAW, id: usize) {
    let view = VIEW.get();
    let hwnd = draw.hdr.hwndFrom;
    let hot = draw.uItemState & (CDIS_HOT | CDIS_SELECTED) != 0;
    let accent = match id {
        ID_START_STOP => !view.running,
        // Only one highlighted button at a time: the next useful step.
        ID_EFFECTS => view.effects_on && view.running,
        ID_SOUND_SETTINGS => view.needs_routing,
        _ => false,
    };
    let (face, text_color) = match (accent, hot) {
        (true, false) => (ACCENT, BACKGROUND),
        (true, true) => (ACCENT_HOT, BACKGROUND),
        (false, false) => (CONTROL, TEXT),
        (false, true) => (CONTROL_HOT, TEXT),
    };
    let mut client = rect(0, 0, 0, 0);
    GetClientRect(hwnd, &mut client);
    let mut text = [0_u16; 32];
    let length = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);

    buffered(draw.hdc, client, |hdc| {
        fill(
            hdc,
            client,
            if id == ID_RESET_EQ { CARD } else { BACKGROUND },
        );
        let mut face_rect = client;
        if draw.uItemState & CDIS_FOCUS != 0 && shows_focus(hwnd) {
            fill_round(hdc, client, view.px(6), TEXT);
            let ring = view.px(2);
            face_rect = rect(
                ring,
                ring,
                client.right - 2 * ring,
                client.bottom - 2 * ring,
            );
        }
        fill_round(hdc, face_rect, view.px(6), face);
        let previous = SelectObject(hdc, SendMessageW(hwnd, WM_GETFONT, 0, 0) as _);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, text_color);
        let format = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
        DrawTextW(hdc, text.as_ptr(), length, &mut client.clone(), format);
        SelectObject(hdc, previous);
    });
}

unsafe fn draw_window(hdc: HDC, dirty: RECT) {
    let view = VIEW.get();
    if view.high_contrast {
        let mut bar = view.rect(METER);
        fill(hdc, dirty, GetSysColor(COLOR_WINDOW));
        fill(hdc, bar, GetSysColor(COLOR_GRAYTEXT));
        bar.right = bar.left + ((bar.right - bar.left) as f32 * view.meter) as i32;
        fill(hdc, bar, GetSysColor(COLOR_HIGHLIGHT));
        return;
    }
    buffered(hdc, dirty, |hdc| {
        fill(hdc, dirty, BACKGROUND);
        fill_round(hdc, view.rect(EFFECTS_CARD), view.px(10), CARD);
        fill_round(hdc, view.rect(EQ_CARD), view.px(10), CARD);
        fill(hdc, view.rect(SEPARATOR), CONTROL);
        let track = view.rect(METER);
        let radius = (track.bottom - track.top) / 2;
        fill_round(hdc, track, radius, CONTROL);
        let width = ((track.right - track.left) as f32 * view.meter) as i32;
        let right = track.left + width;
        fill_round(hdc, RECT { right, ..track }, radius, ACCENT);
    });
}

unsafe fn high_contrast() -> bool {
    let mut info: HIGHCONTRASTW = std::mem::zeroed();
    info.cbSize = size_of::<HIGHCONTRASTW>() as u32;
    let data = &raw mut info as _;
    SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.cbSize, data, 0);
    info.dwFlags & HCF_HIGHCONTRASTON != 0
}

pub fn activate_running_window() -> bool {
    unsafe {
        // Held until the process ends.
        CreateMutexW(null(), 0, w!("RustySoundSingleInstance"));
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        // The other instance may still be creating its window.
        let mut hwnd = null_mut();
        for _ in 0..20 {
            hwnd = FindWindowW(CLASS_NAME, null());
            if !hwnd.is_null() {
                break;
            }
            Sleep(100);
        }
        // Only the process the user just started may hand over the foreground.
        SetForegroundWindow(hwnd);
        PostMessageW(hwnd, WM_ACTIVATE_WINDOW, 0, 0);
        true
    }
}

unsafe fn restore_window(hwnd: HWND) {
    ShowWindow(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let check = if VIEW.get().effects_on { MF_CHECKED } else { 0 };
    let menu = CreatePopupMenu();
    AppendMenuW(menu, 0, MENU_OPEN as usize, w!("Open RustySound"));
    AppendMenuW(menu, check, MENU_EFFECTS as usize, w!("Effects"));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, 0, MENU_EXIT as usize, w!("Exit"));
    SetMenuDefaultItem(menu, MENU_OPEN as u32, 0);
    let mut point = POINT { x: 0, y: 0 };
    GetCursorPos(&mut point);
    // Both calls around the menu are needed for it to close on an outside click.
    SetForegroundWindow(hwnd);
    let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
    let choice = TrackPopupMenu(menu, flags, point.x, point.y, 0, hwnd, null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    match choice {
        MENU_OPEN => restore_window(hwnd),
        MENU_EFFECTS => with_state(|state| state.toggle_effects()),
        MENU_EXIT => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

/// Text color, background color and brush for labels and drop-down lists.
unsafe fn set_colors(hdc: HDC, text: u32, background: u32) -> LRESULT {
    SetTextColor(hdc, text);
    SetBkColor(hdc, background);
    SetDCBrushColor(hdc, background);
    GetStockObject(DC_BRUSH) as LRESULT
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // Opening another program can run a message loop, so the state must be free.
        WM_COMMAND if wparam & 0xffff == ID_SOUND_SETTINGS => {
            let target = w!("ms-settings:sound");
            ShellExecuteW(hwnd, w!("open"), target, null(), null(), SW_SHOW);
        }
        WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
            let focus = GetFocus();
            if IsChild(hwnd, focus) != 0 {
                update_view(|view| view.focus = focus);
            }
        }
        WM_ACTIVATE if wparam >> 16 == 0 && !VIEW.get().focus.is_null() => {
            SetFocus(VIEW.get().focus);
        }
        WM_SETTINGCHANGE => {
            let high_contrast = high_contrast();
            if VIEW.get().high_contrast != high_contrast {
                update_view(|view| view.high_contrast = high_contrast);
                with_state(|state| state.apply_theme());
            }
        }
        WM_COMMAND => {
            let notification = (wparam >> 16 & 0xffff) as u32;
            with_state(|state| state.command(wparam & 0xffff, notification));
        }
        WM_HSCROLL | WM_VSCROLL => {
            let code = (wparam & 0xffff) as u32;
            with_state(|state| state.slider_moved(lparam as HWND, code));
        }
        WM_TIMER => with_state(|state| state.show_status()),
        WM_TRAY => match lparam as u32 {
            WM_LBUTTONUP => restore_window(hwnd),
            WM_RBUTTONUP => show_tray_menu(hwnd),
            _ => {}
        },
        WM_ACTIVATE_WINDOW => restore_window(hwnd),
        // In high contrast mode Windows draws everything in the user's own colors.
        WM_NOTIFY | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX if VIEW.get().high_contrast => {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_NOTIFY if (*(lparam as *const NMHDR)).code == NM_CUSTOMDRAW => {
            let draw = &*(lparam as *const NMCUSTOMDRAW);
            if draw.dwDrawStage != CDDS_PREPAINT {
                return 0;
            }
            match draw.hdr.idFrom {
                id @ ID_FX.. => draw_slider(draw.hdc, draw.hdr.hwndFrom, id),
                id => draw_button(draw, id),
            }
            return CDRF_SKIPDEFAULT as LRESULT;
        }
        WM_CTLCOLORSTATIC => {
            let style = GetDlgCtrlID(lparam as HWND) as usize;
            let text = match style & !LABEL_ON_CARD {
                LABEL_MUTED => MUTED,
                LABEL_ACCENT => ACCENT,
                _ => TEXT,
            };
            let on_card = style & LABEL_ON_CARD != 0;
            return set_colors(wparam as HDC, text, if on_card { CARD } else { BACKGROUND });
        }
        WM_CTLCOLORLISTBOX => return set_colors(wparam as HDC, TEXT, CONTROL),
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut paint);
            draw_window(hdc, paint.rcPaint);
            EndPaint(hwnd, &paint);
        }
        // Minimize to the tray. Nothing to refresh there, so let the process sleep.
        WM_SIZE if wparam as u32 == SIZE_MINIMIZED => {
            KillTimer(hwnd, TIMER_STATUS);
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_SIZE => {
            SetTimer(hwnd, TIMER_STATUS, TIMER_INTERVAL_MS, None);
        }
        WM_DPICHANGED => {
            update_view(|view| view.dpi = (wparam & 0xffff) as i32);
            let r = &*(lparam as *const RECT);
            let (width, height) = (r.right - r.left, r.bottom - r.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(hwnd, null_mut(), r.left, r.top, width, height, flags);
            with_state(|state| state.layout());
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_STATUS);
            if let Some(mut state) = STATE.take() {
                state.update_tray(NIM_DELETE);
                state.save();
                state.backend.stop_engine();
                for font in state.fonts {
                    DeleteObject(font);
                }
            }
            PostQuitMessage(0);
        }
        // Explorer restarted and forgot the icon.
        _ if message >= 0xC000 && message == RegisterWindowMessageW(w!("TaskbarCreated")) => {
            with_state(|state| state.update_tray(NIM_ADD));
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

pub fn run(settings: AppSettings, backend: Box<dyn UiBackend>) -> Result<(), String> {
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        });
        let instance = GetModuleHandleW(null());
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            // Resource 1 is the icon embedded by rustysound-app/build.rs.
            hIcon: LoadIconW(instance, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS_NAME,
            ..std::mem::zeroed()
        };
        if RegisterClassW(&window_class) == 0 {
            return Err("RegisterClassW failed".to_owned());
        }
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(
            0,
            CLASS_NAME,
            w!("RustySound"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW failed".to_owned());
        }
        let high_contrast = high_contrast();
        update_view(|view| view.high_contrast = high_contrast);

        let dpi = GetDpiForWindow(hwnd);
        update_view(|view| view.dpi = dpi as i32);
        let mut frame = VIEW.get().rect(rect(0, 0, CLIENT_WIDTH, CLIENT_HEIGHT));
        AdjustWindowRectExForDpi(&mut frame, style, 0, 0, dpi);
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            width,
            height,
            SWP_NOMOVE | SWP_NOZORDER,
        );

        let none = (null_mut(), null_mut());
        let mut state = State {
            settings,
            backend,
            devices: Vec::new(),
            hwnd,
            controls: Vec::with_capacity(64),
            fonts: [null_mut(); 4],
            status: null_mut(),
            detail: null_mut(),
            hint: null_mut(),
            start_stop: null_mut(),
            effects: null_mut(),
            preset: null_mut(),
            output: null_mut(),
            reset: null_mut(),
            sound_settings: null_mut(),
            fx: [none; 5],
            master: none,
            eq: [none; EQ_BANDS],
            eq_names: [null_mut(); EQ_BANDS],
            shown: Default::default(),
            before_reset: None,
            custom: None,
            clipped_at: None,
        };
        state.build()?;
        state.apply_theme();
        // Without it sliders still work, they just read out plain numbers.
        let _ = state.describe_sliders();
        state.list_devices();
        state.layout();
        state.show_settings();
        state.show_status();
        SetFocus(state.effects);
        state.update_tray(NIM_ADD);
        STATE.set(Some(state));
        ShowWindow(hwnd, SW_SHOW);

        let mut message: MSG = std::mem::zeroed();
        loop {
            match GetMessageW(&mut message, null_mut(), 0, 0) {
                -1 => return Err("GetMessageW failed".to_owned()),
                0 => return Ok(()),
                _ => {}
            }
            // Handles Tab, arrow keys and focus cues between the controls.
            if IsDialogMessageW(hwnd, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}
