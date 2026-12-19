fn main() {
    // Startup orchestration will be added after the Win32 and audio lifecycle
    // contracts are defined. Keep this entry point intentionally side-effect free.
    let _ = (
        rustysound_core::PROJECT_NAME,
        rustysound_audio::BACKEND_STATUS,
        rustysound_ui::UI_BACKEND,
    );
}
