# RAM investigation — hypotheses, not findings

No profiler measurements are available yet. These items are candidates to measure, not established causes of high memory use.

| Candidate | Why inspect it | Evidence needed |
|---|---|---|
| JUCE framework/runtime | The application is a JUCEApplication and its UI is JUCE-based. | Module map, heap snapshots, private bytes with UI open/closed. |
| GUI component tree and rendering | The controller owns main-window and tray objects; GPU rendering is configurable. | Working set/private bytes with window open, hidden and tray-only; GPU setting A/B. |
| Device collections and notifications | Controller maintains device vectors and device/session/power notifications. | Heap snapshots across repeated device changes and suspend/resume. |
| Timer/controller lifetime | Controller is process-lifetime singleton and uses a JUCE timer. | Thread/timer inventory and shutdown/restart tests. |
| Logging and settings | Logger and settings are controller-owned. | File handles, buffers, allocations and I/O frequency over a long idle run. |
| Audio passthrough and DSP | Separate components are constructed and retained while audio is active. | Thread/stack/buffer inventory, callback allocation audit, active-vs-idle profile. |

## Required measurement discipline

Compare the same machine, Windows build, driver version, audio endpoint, sample rate, buffer size and application settings. Capture at least five runs per scenario and report medians. Include both Private Bytes and Private Working Set; a smaller Working Set alone can simply mean Windows paged memory out.

Do not optimize a candidate until its contribution is measured and its behavior is covered by a regression test.
