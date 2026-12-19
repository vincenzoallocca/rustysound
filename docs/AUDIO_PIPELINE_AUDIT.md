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


## WASAPI capture/playback inspection

Inspected the legacy implementation in
`audiopassthru/src/sndDevices/sndDevicesDoCapture.cpp` and
`sndDevicesDoPlayback.cpp`.

### Capture observations

- The worker polls with `Sleep(1)` while waiting for enough capture frames
  relative to playback queue depth. This is a polling design, not an event-driven
  WASAPI loop.
- It queries capture and playback padding, then drains capture packets using
  `GetNextPacketSize()`, `GetBuffer()`, and `ReleaseBuffer()`.
- The source explicitly releases each capture packet immediately after copying
  its samples into an internal float buffer.
- It handles silent, data-discontinuity and timestamp-error packet flags.
- It computes target capture quantity from available playback capacity and
  uses half/quarter-buffer thresholds to avoid underrun.
- It returns an internal playback buffer pointer and frame count to the caller.
  The pointer is owned by the sound-device handle; it is not an independently
  owned packet allocation.

### Playback observations

- It queries playback padding and clamps the submitted frame count to available
  capacity.
- For nonzero frame counts it obtains a render region with
  `IAudioRenderClient::GetBuffer()`, copies interleaved float samples, then
  calls `ReleaseBuffer()`.
- The implementation uses a float pointer for the render region. The actual
  stream format and buffer-size assumptions must be validated during device
  initialization before a Rust FFI boundary can safely expose it.
- Integer upsampling currently repeats each input frame. It is not a
  high-quality sample-rate converter; preserve this behavior until compatibility
  requirements and reference tests are agreed.

### Concrete risks to address before replacing the backend

1. The capture wait loop uses 1 ms sleeps and repeated padding/packet polling.
   An event-driven WASAPI implementation may reduce wakeups, but must be
   benchmarked for latency and glitch behavior rather than assumed better.
2. In the capture path, the playback client's `Start()` result when resuming
   playback is assigned but not checked at the point inspected. The
   start/stop helper also overwrites HRESULT values and returns success without
   checking them. Error propagation needs a dedicated fix and regression tests.
3. The worker's stop flag is shared between threads. Its declaration and all
   accesses must be checked for atomicity/data-race safety before porting.
4. The internal capture/playback buffers are reused across calls. Their
   allocation, maximum capacity and reinitialization lifecycle live elsewhere
   in the sound-device module and remain to be audited.
5. The code assumes float samples at the processing boundary. Validate
   WAVEFORMATEXTENSIBLE subtype, valid bits, channel mask, frame alignment and
   actual WASAPI mix/render formats before treating every device buffer as f32.

### Rust implementation consequence

The new `BufferPlan` primitive in `rustysound-audio` computes interleaved
f32 storage sizes with checked arithmetic and validates the legacy upsample
ratio range (1..=16). It is a control-plane planning helper: call it before
starting audio and use its result to allocate reusable buffers. It does not
yet implement WASAPI, allocate on the audio thread, or prove compatibility
with every device format.

Next audit: trace where the legacy sound-device buffers are allocated and
resized, inspect initialization of capture/render clients and event flags, and
verify the stop flag's type and synchronization.


## Buffer ownership, allocation and stop synchronization

Further inspection of `sndDevicesReInit.cpp`, `sndDevicesInit.cpp`,
`sndDevicesSetupDevices.cpp` and `sndDevices.h` establishes:

- The sound-device handle owns three reusable float buffers:
  capture, playback and file-playback. Their pointers and allocation sizes are
  stored directly in the handle.
- Reinitialization computes capture/playback sample capacities from sample
  rate, channel count and configured buffer duration, then allocates with
  `calloc`. If the required size changes, the old allocation is freed and
  replaced. This work belongs to device reinitialization, not the steady-state
  packet loop.
- The capture allocation may use the playback channel count when upsampling
  and playback has more channels, because the legacy playback routine copies
  channel-corrected data back into the capture buffer before repeating frames.
- Shutdown frees all three buffers. Correct Rust ownership therefore needs a
  device-session lifetime that outlives the worker and is dropped only after
  the worker has fully stopped.
- The stop member is declared as a plain C++ `int` in the shared handle and
  is written by device/reinitialization paths while read by the audio loop.
  From these declarations alone, there is no visible atomic or lock protecting
  it. This is a potential data race in the legacy implementation; confirm all
  access sites and compiler/platform assumptions before designing the Rust
  equivalent. Rust must use explicit synchronization (for example an atomic
  stop flag with documented ordering), not mirror the plain integer.
- Capture and render clients are initialized in shared mode. Capture uses
  loopback flags, `GetMixFormat`, `Initialize`, `GetBufferSize` and
  `GetService(IAudioCaptureClient)`. Playback similarly queries the mix
  format, checks support / closest match for some devices, initializes the
  client, obtains buffer size and gets `IAudioRenderClient`.
- The setup path allocates COM-owned format structures through WASAPI and
  releases them with `CoTaskMemFree`. These allocations happen during setup,
  not per audio packet.
- The inspected setup code uses polling rather than registering an event
  handle for the capture/render clients. Event-driven mode remains a possible
  redesign, not a proven optimization until measured for CPU, latency and
  glitch rate.

### Revised Rust ownership rules

1. A device session owns the capture/render clients and all preallocated
   application buffers.
2. The worker borrows that session for its full lifetime; the session cannot
   be dropped or reinitialized while the worker is running.
3. Reconfiguration first requests stop, waits for confirmed worker exit, then
   releases COM interfaces and resizes buffers.
4. Stop signaling is atomic or otherwise synchronized and has a documented
   memory-ordering contract.
5. Audio packet processing performs no heap allocation. Buffer planning and
   allocation happen before the worker starts.
6. COM format pointers returned by WASAPI are wrapped in RAII owners and
   released with the matching COM allocator; they must never be passed to
   Rust's global allocator.


## Stop-flag access trace (source-level)

The repository-wide tree was used to identify the relevant device implementation
files, then the following direct access sites were inspected:

| File | Access | Context |
| --- | --- | --- |
| `sndDevices.h` | declaration | Plain `int` member in the shared device handle |
| `sndDevicesDoCapture.cpp` | read | Audio worker loop checks for value 1 |
| `sndDevicesDoCapture.cpp` | write | Capture start clears it; capture stop sets it |
| `sndDevicesReInit.cpp` | writes | Initialization clears it; device-change/reinit paths set it |
| `sndDevicesInit.cpp` | write | Shutdown requests the recording thread to exit |
| `sndDevicesDeviceCallbacks.cpp` | writes | Device add/remove/state callbacks request worker exit |

The source-level search found no atomic declaration or lock at these sites.
The worker reads the member while several control/device-notification paths
write it, so this is a concrete unsynchronized cross-thread access in the
legacy source and a C++ data-race risk. This is not a runtime race-detector
result. A complete concurrency proof still requires tracing the lifetime and
serialization of the shared handle and every callback.

The Rust `WorkerStopSignal` now models this specific communication with an
`AtomicBool`: the requesting side stores with Release ordering and the worker
loads with Acquire ordering. Reset is explicitly restricted to the interval
after the old worker has joined. This primitive is not yet wired to WASAPI or
the legacy C++ worker.

## First owned Rust buffer set

The audio crate now includes `AudioBufferSet`, owning reusable capture,
playback and file-playback `Vec<f32>` buffers. It allocates them through
fallible reservation before worker startup and exposes slices rather than
resizable vectors. The constructor validates the public `BufferPlan` fields
with checked arithmetic before allocating.

This gives the migration a testable ownership primitive matching the three
application-side buffers observed in the legacy sound-device handle. It does
not yet prove that the legacy three buffers always have identical capacities;
the eventual WASAPI session must derive each capacity from the validated
capture/render formats and actual queue requirements. No allocation-free
real-time claim is made for a live audio path until the worker is implemented
and instrumented.
