#include "DfxDsp.h"
#include <cstdint>
#include <new>

extern "C" {

void* rustysound_dfx_create() noexcept {
    try {
        return new DfxDsp();
    } catch (...) {
        return nullptr;
    }
}

void rustysound_dfx_destroy(void* instance) noexcept {
    delete static_cast<DfxDsp*>(instance);
}

int rustysound_dfx_set_signal_format(
    void* instance,
    int bits_per_sample,
    int channels,
    int sample_rate,
    int valid_bits
) noexcept {
    if (instance == nullptr) return -1;
    return static_cast<DfxDsp*>(instance)->setSignalFormat(
        bits_per_sample, channels, sample_rate, valid_bits
    );
}

// FxSound's existing passthrough supplies interleaved 32-bit float buffers
// through the historical short* ABI. Keep that exact ABI adaptation here.
int rustysound_dfx_process_audio(
    void* instance,
    float* input,
    float* output,
    int sample_frames,
    int check_duplicate_buffers
) noexcept {
    if (instance == nullptr || input == nullptr || output == nullptr || sample_frames < 0) {
        return -1;
    }
    return static_cast<DfxDsp*>(instance)->processAudio(
        reinterpret_cast<short int*>(input),
        reinterpret_cast<short int*>(output),
        sample_frames,
        check_duplicate_buffers
    );
}

void rustysound_dfx_eq_on(void* instance, int enabled) noexcept {
    if (instance != nullptr) {
        static_cast<DfxDsp*>(instance)->eqOn(enabled != 0);
    }
}

void rustysound_dfx_power_on(void* instance, int enabled) noexcept {
    if (instance != nullptr) {
        static_cast<DfxDsp*>(instance)->powerOn(enabled != 0);
    }
}

void rustysound_dfx_set_effect_value(void* instance, int effect, float value) noexcept {
    if (instance != nullptr && effect >= 0 && effect < DfxDsp::NumEffects) {
        static_cast<DfxDsp*>(instance)->setEffectValue(
            static_cast<DfxDsp::Effect>(effect), value
        );
    }
}

void rustysound_dfx_set_master_gain(void* instance, float gain_db) noexcept {
    if (instance != nullptr) {
        static_cast<DfxDsp*>(instance)->setMasterGain(gain_db);
    }
}

void rustysound_dfx_set_eq_band(void* instance, int band, float gain_db) noexcept {
    if (instance != nullptr && band >= 0 && band < static_cast<DfxDsp*>(instance)->getNumEqBands()) {
        static_cast<DfxDsp*>(instance)->setEqBandBoostCut(band, gain_db);
    }
}

void rustysound_dfx_set_eq_band_frequency(void* instance, int band, float frequency_hz) noexcept {
    if (instance != nullptr && band >= 0 && band < static_cast<DfxDsp*>(instance)->getNumEqBands()) {
        static_cast<DfxDsp*>(instance)->setEqBandFrequency(band, frequency_hz);
    }
}

void rustysound_dfx_set_num_bands(void* instance, int num_bands) noexcept {
    if (instance != nullptr && num_bands > 0 && num_bands <= 31) {
        static_cast<DfxDsp*>(instance)->setNumBands(num_bands);
    }
}

int rustysound_dfx_get_num_eq_bands(void* instance) noexcept {
    if (instance == nullptr) return 0;
    return static_cast<DfxDsp*>(instance)->getNumEqBands();
}

float rustysound_dfx_get_eq_band_frequency(void* instance, int band) noexcept {
    if (instance == nullptr || band < 0 || band >= static_cast<DfxDsp*>(instance)->getNumEqBands()) {
        return 0.0f;
    }
    return static_cast<DfxDsp*>(instance)->getEqBandFrequency(band);
}

void rustysound_dfx_get_spectrum_values(void* instance, float* values, int array_size) noexcept {
    if (instance != nullptr && values != nullptr && array_size > 0) {
        static_cast<DfxDsp*>(instance)->getSpectrumBandValues(values, array_size);
    }
}

}
