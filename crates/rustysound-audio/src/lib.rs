//! Audio-device and FxSound virtual-driver integration boundary.
//!
//! The existing driver and passthrough protocol are preserved during the
//! migration. No device is opened by this crate yet.

pub const BACKEND_STATUS: &str = "migration scaffold; driver integration pending";

/// Fixed-size audio format description suitable for passing across the
/// application/audio boundary without heap allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub frames_per_buffer: u32,
}

impl AudioFormat {
    pub const fn is_valid(self) -> bool {
        self.sample_rate_hz > 0 && self.channels > 0 && self.frames_per_buffer > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_sized_formats() {
        let format = AudioFormat {
            sample_rate_hz: 48_000,
            channels: 2,
            frames_per_buffer: 0,
        };

        assert!(!format.is_valid());
    }
}
