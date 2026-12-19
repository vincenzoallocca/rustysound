# Upstream application audit

This records facts verified directly in upstream source. It is an architectural reading, not a runtime profile.

## Startup sequence (fxsound/Source/Main.cpp)

The current application derives from JUCEApplication. Its startup path:

1. Installs an unhandled-exception filter and records the process start tick.
2. Initializes COM with CoInitializeEx(..., COINIT_MULTITHREADED); on successful initialization it configures COM security.
3. Installs the custom JUCE look-and-feel and sets the working directory.
4. Calls FxController::getInstance().initConfig(commandline).
5. Constructs AudioPassthru.
6. Constructs FxMainWindow and FxSystemTrayView.
7. Calls FxController::init(...) with those objects.

Configuration is loaded before the audio passthrough and UI objects are connected to the controller.

## Shutdown sequence

When the main window exists, shutdown saves a modified preset and stops the controller timer, destroys the audio passthrough, disconnects UI Automation providers before destroying desktop components, destroys the tray view and main window, then disconnects UI Automation providers again after window teardown. Finally it releases localization/look-and-feel state and calls CoUninitialize().

The two UI Automation cleanup passes are intentional and must not be dropped during a UI rewrite.

## Controller responsibilities (GUI/FxController.h/.cpp)

The controller is much more than a view-model. It currently owns or coordinates:

- a JUCE Timer and a hidden Win32 message window;
- hotkey registration and session notifications;
- power suspend/resume notifications;
- settings, presets, device preferences and output selection;
- audio passthrough and the DSP object;
- tray/window visibility, notifications, theme and language;
- device-change handling and HDMI reconnect/failover behavior;
- logging, update checks and restart/crash-recovery behavior.

It is a singleton created with a process-lifetime heap allocation. It also contains JUCE CriticalSection members and dynamically sized device collections. Those are audit targets, not proof of a leak or a measured RAM problem.

## Migration implications

- Split controller responsibilities into explicit Rust services instead of translating the monolithic class line by line.
- Keep a dedicated Win32 message-only/hidden window for OS notifications, hotkeys and session events where appropriate.
- Model startup and shutdown as explicit state transitions. Preserve current ordering until integration tests prove a safer alternative.
- Preserve device selection, HDMI failover, presets, hotkeys, accessibility, restart and command-line behavior as compatibility requirements.
- Never put settings persistence, logging, allocations or blocking locks in the real-time audio callback.
- Do not remove the JUCE application until Rust has feature parity for corresponding lifecycle and OS integrations.

## Still unknown

The exact app-to-driver protocol, passthrough thread model, callback contract, buffer ownership, device enumeration path and DSP call graph still require inspection of the separate passthrough/DSP source components. No claims about their implementation or memory cost are made here.
