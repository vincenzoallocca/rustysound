# Audio pipeline source audit

This is a source-level audit of the existing passthrough and DSP code. It is
not a runtime trace and does not prove that the current implementation has
dropouts, leaks, or excessive memory use.

## Current pipeline

The public AudioPassthru wrapper owns AudioPassthruPrivate through a raw
pointer. The private implementation owns/uses the shared sound-device handle
and a processing-thread handle. The sound-device handle and callback pointer
are static members, so they are process-global rather than per-instance.

The controller initializes the passthrough, attaches its DfxDsp instance,
enumerates outputs, and registers itself as the callback. Its timer is started
at 100 ms. That timer calls AudioPassthru::processTimer(), which checks whether
the worker thread needs to start/restart and performs sound-device reinitialization.

The worker thread is created with CreateThread. It initializes COM on that
thread, raises its priority to THREAD_PRIORITY_TIME_CRITICAL, starts capture,
then loops:

1. Check the stop flag.
2. Capture an audio buffer.
3. Check device/capture status.
4. Set DSP signal format for the current WAVEFORMATEX.
5. Process the buffer in place through DfxDsp::processAudio.
6. Check stop/device status again.
7. Play the processed buffer unless muted.

On exit it stops capture. Shutdown signals the worker to stop and polls its
thread state, with a bounded wait loop, before restoring the default playback
device and freeing sound-device state.

## DSP behavior

DfxDsp is another PIMPL wrapper with a heap-allocated DfxDspPrivate. The DSP
engine is initialized in the private constructor. Its processAudio method calls
processTimer on every audio block before calling dfxpUniversalModifySamples.

That processTimer checks an update-from-registry flag, may update EQ settings,
and may call dfxpCommunicateAll. This is a key real-time audit point: determine
whether registry reads or communication can block/allocate, and move all
control-plane work away from the audio thread without changing the engine's
required synchronization semantics.

## Confirmed engineering constraints

- The audio worker is a dedicated high-priority thread; do not casually replace
  it with a general-purpose async executor.
- COM is initialized on the worker thread. Preserve the required apartment
  model for WASAPI/device APIs.
- The capture, in-place DSP and playback ordering is part of the audio contract.
- Device changes can terminate the worker and cause reinitialization.
- The shared sound-device handle and callback pointer imply singleton/global
  assumptions. A Rust wrapper must make ownership and shutdown ordering explicit.
- The DSP's processTimer is called from processAudio, therefore from the audio
  worker. This needs a thread-safety/real-time audit before porting.
- The audio worker stop path, device failover, mute behavior and default-device
  restoration must be regression-tested.

## Next inspection targets

1. Inspect sndDevicesDoCapture and sndDevicesDoPlayback for buffer allocation,
   event waits, COM object ownership and WASAPI buffer release.
2. Inspect all paths that set or read DSP parameters concurrently with
   processAudio. Establish whether the engine expects serialized calls.
3. Identify the exact driver endpoint and device-ID assumptions.
4. Record sample formats, frame counts, channel handling and mono-device
   behavior from the device layer.
5. Build a deterministic DSP reference-vector harness before any DSP rewrite.

## Rust migration direction

The first Rust audio milestone should be an ownership-safe orchestration layer
that preserves the existing native passthrough/DSP implementation behind a
narrow FFI boundary. Only after the protocol, buffer lifetime and callback
contract are documented should the passthrough implementation itself be
replaced. The driver repository remains untouched.


## Additional real-time finding: DSP settings update path

The source confirms that DfxDspPrivate::processAudio() invokes
DfxDspPrivate::processTimer() before processing every non-empty captured
buffer. processTimer() checks update_from_registry_; when set, it calls
eqUpdateFromRegistry(), clears the flag, and conditionally calls
dfxpCommunicateAll() when EQ settings changed.

This is not evidence that every audio block performs a registry read: the
update path is conditional on update_from_registry_. It does establish that
the control-plane update is entered from the high-priority audio worker when
the flag is set. The implementation of eqUpdateFromRegistry() and the DSP
library's synchronization behavior must be inspected before moving this work.

Migration rule: do not simply move dfxpCommunicateAll() to another thread.
First establish whether the DSP library permits parameter updates concurrently
with dfxpUniversalModifySamples(). If it does not, use a bounded handoff and
apply the update at a known audio-thread boundary. If it does, keep the slow
configuration read on a control thread and publish a complete immutable
parameter snapshot. In either case, preserve the current ordering and avoid
locks that can block the audio worker.
