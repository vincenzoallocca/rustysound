//! Audio-device and FxSound virtual-driver integration boundary.
//!
//! The existing driver and passthrough protocol are preserved during the
//! migration. This crate currently contains platform-independent planning
//! primitives only; it does not open devices or process live audio.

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

/// A checked description of the storage required for one interleaved f32
/// processing buffer. Compute this on the control thread, before audio starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferPlan {
    pub frames: usize,
    pub channels: usize,
    pub sample_count: usize,
    pub byte_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferPlanError {
    InvalidFormat,
    InvalidUpsampleRatio,
    SizeOverflow,
}

impl BufferPlan {
    /// Build a storage plan for capture frames after applying the legacy
    /// passthrough's supported integer upsample ratio (1..=16).
    pub fn for_format(
        format: AudioFormat,
        upsample_ratio: u8,
    ) -> Result<Self, BufferPlanError> {
        if !format.is_valid() {
            return Err(BufferPlanError::InvalidFormat);
        }
        if !(1..=16).contains(&upsample_ratio) {
            return Err(BufferPlanError::InvalidUpsampleRatio);
        }

        let frames = usize::try_from(format.frames_per_buffer)
            .map_err(|_| BufferPlanError::SizeOverflow)?
            .checked_mul(usize::from(upsample_ratio))
            .ok_or(BufferPlanError::SizeOverflow)?;
        let channels = usize::from(format.channels);
        let sample_count = frames
            .checked_mul(channels)
            .ok_or(BufferPlanError::SizeOverflow)?;
        let byte_count = sample_count
            .checked_mul(std::mem::size_of::<f32>())
            .ok_or(BufferPlanError::SizeOverflow)?;

        Ok(Self {
            frames,
            channels,
            sample_count,
            byte_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo_format() -> AudioFormat {
        AudioFormat {
            sample_rate_hz: 48_000,
            channels: 2,
            frames_per_buffer: 480,
        }
    }

    #[test]
    fn rejects_zero_sized_formats() {
        let mut format = stereo_format();
        format.frames_per_buffer = 0;
        assert_eq!(
            BufferPlan::for_format(format, 1),
            Err(BufferPlanError::InvalidFormat)
        );
    }

    #[test]
    fn computes_interleaved_f32_storage_with_upsampling() {
        let plan = BufferPlan::for_format(stereo_format(), 2).unwrap();
        assert_eq!(plan.frames, 960);
        assert_eq!(plan.channels, 2);
        assert_eq!(plan.sample_count, 1_920);
        assert_eq!(plan.byte_count, 7_680);
    }

    #[test]
    fn rejects_upsample_ratios_outside_legacy_range() {
        assert_eq!(
            BufferPlan::for_format(stereo_format(), 17),
            Err(BufferPlanError::InvalidUpsampleRatio)
        );
    }
}
