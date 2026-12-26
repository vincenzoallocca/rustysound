//! Flat, anti-aliased drawing on plain GDI. GDI+ or Direct2D would do this too,
//! but each loads extra DLLs and private memory.

use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, FillRect, GetPixel,
    GetStockObject, SelectObject, SetDCBrushColor, SetPixelV, SetViewportOrgEx, CLR_INVALID,
    DC_BRUSH, HDC, SRCCOPY,
};

/// 0xRRGGBB to the 0x00BBGGRR order GDI expects.
const fn rgb(hex: u32) -> COLORREF {
    (hex & 0xff) << 16 | hex & 0xff00 | hex >> 16
}

pub const BACKGROUND: COLORREF = rgb(0x161616);
pub const CARD: COLORREF = rgb(0x212121);
pub const CONTROL: COLORREF = rgb(0x333333);
pub const CONTROL_HOT: COLORREF = rgb(0x404040);
pub const TEXT: COLORREF = rgb(0xF2F2F2);
pub const MUTED: COLORREF = rgb(0xA6A6A6);
pub const ACCENT: COLORREF = rgb(0xF0703A);
pub const ACCENT_HOT: COLORREF = rgb(0xFF8A57);
pub const DISABLED: COLORREF = rgb(0x8F8F8F);

fn mix(from: COLORREF, to: COLORREF, amount: f32) -> COLORREF {
    [0, 8, 16].into_iter().fold(0, |color, shift| {
        let a = (from >> shift & 0xff) as f32;
        let b = (to >> shift & 0xff) as f32;
        color | ((a + (b - a) * amount).round() as u32) << shift
    })
}

pub unsafe fn fill(hdc: HDC, rect: RECT, color: COLORREF) {
    SetDCBrushColor(hdc, color);
    FillRect(hdc, &rect, GetStockObject(DC_BRUSH));
}

/// Rounded rectangle; a square with `radius` of half its side is a circle.
pub unsafe fn fill_round(hdc: HDC, r: RECT, radius: i32, color: COLORREF) {
    let radius = radius
        .min((r.right - r.left) / 2)
        .min((r.bottom - r.top) / 2);
    let (top, bottom) = (r.top + radius, r.bottom - radius);
    let (left, right) = (r.left + radius, r.right - radius);
    fill(hdc, RECT { left, right, ..r }, color);
    fill(
        hdc,
        RECT {
            top,
            bottom,
            right: left,
            ..r
        },
        color,
    );
    fill(
        hdc,
        RECT {
            top,
            bottom,
            left: right,
            ..r
        },
        color,
    );

    for y in 0..radius {
        for x in 0..radius {
            let distance = (radius as f32 - x as f32 - 0.5).hypot(radius as f32 - y as f32 - 0.5);
            let coverage = (radius as f32 + 0.5 - distance).clamp(0.0, 1.0);
            if coverage == 0.0 {
                continue;
            }
            for (px, py) in [
                (r.left + x, r.top + y),
                (r.right - 1 - x, r.top + y),
                (r.left + x, r.bottom - 1 - y),
                (r.right - 1 - x, r.bottom - 1 - y),
            ] {
                let below = GetPixel(hdc, px, py);
                if below != CLR_INVALID {
                    SetPixelV(hdc, px, py, mix(below, color, coverage));
                }
            }
        }
    }
}

/// Draw `rect` off-screen, then copy it over in one step so it never flickers.
pub unsafe fn buffered(hdc: HDC, rect: RECT, draw: impl FnOnce(HDC)) {
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let memory = CreateCompatibleDC(hdc);
    let bitmap = CreateCompatibleBitmap(hdc, width, height);
    let previous = SelectObject(memory, bitmap);
    SetViewportOrgEx(memory, -rect.left, -rect.top, std::ptr::null_mut());
    draw(memory);
    BitBlt(
        hdc, rect.left, rect.top, width, height, memory, rect.left, rect.top, SRCCOPY,
    );
    SelectObject(memory, previous);
    DeleteObject(bitmap);
    DeleteDC(memory);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_converted_and_mixed_per_channel() {
        assert_eq!(rgb(0x112233), 0x332211);
        assert_eq!(mix(0x000000, 0xFF8040, 0.0), 0x000000);
        assert_eq!(mix(0x000000, 0xFF8040, 1.0), 0xFF8040);
        assert_eq!(mix(0x000000, 0x804020, 0.5), 0x402010);
    }
}
