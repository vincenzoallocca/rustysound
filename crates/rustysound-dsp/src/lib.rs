//! DSP migration target.
//!
//! Do not replace the reference C/C++ DSP until numerical equivalence tests
//! and real-time safety checks exist. The initial Rust implementation will
//! use fixed-size state and caller-owned buffers.

/// Applies a linear gain to a caller-owned mono/stereo sample slice.
/// This tiny primitive is not a replacement for FxSound's DSP engine.
pub fn apply_gain(samples: &mut [f32], gain: f32) {
    for sample in samples {
        *sample *= gain;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_gain_in_place() {
        let mut samples = [0.25, -0.5, 1.0];
        apply_gain(&mut samples, 2.0);
        assert_eq!(samples, [0.5, -1.0, 2.0]);
    }
}
