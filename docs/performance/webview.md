# Webview performance

How a Ladybird frame reaches the screen in Elaris, where the time goes, and what is left to do.
Measured on macOS (Apple Silicon, 60 Hz display), default 960×640 pt window at 2× (1920×1280
device pixels).

## Pipeline

Ladybird runs on an engine thread of its own (`src/engine/`); the UI thread never calls it and
never waits on it.

1. WebContent renders; Ladybird's Compositor presents into a shared CPU backing store, paced by
   its own display link (`Services/Compositor/VSyncScheduler.cpp`), and tells the UI process over IPC.
2. The engine thread sleeps in Ladybird's event loop (`elaris_ladybird_wait`) until that IPC, a
   Ladybird timer, or a command from the page wakes it (`elaris_ladybird_wake`, which any thread
   may call). Nothing polls.
3. On `ReadyToPaint` it skips frames already shown (by serial) or laid out at a stale scale, then
   `elaris_ladybird_copy_frame` converts the displayed BGRx bitmap into an owned RGBA `Vec`.
4. `Pixels::replace` swaps in the complete frame and wakes the window. Rune copies the whole
   image into its atlas page and uploads it on its next frame. If no reader holds the old
   buffer, the engine can reuse it for the next bitmap of the same byte length. It keeps at
   most one spare across all views, capped at 16 MiB, and releases it after 200 ms of bitmap
   inactivity or when a view hides or closes. GPU frames need no spare or timer.
5. The UI thread's `Page::poll`, at the start of each Rune frame, forwards viewport, focus and
   navigation as commands, and reads titles, URLs, loading state and errors back from a channel.
   While frames keep coming it asks Rune for the next display frame, so Rune draws at the
   display's rate rather than only when pixels wake it.

The view is not rebuilt for a new frame unless its size changed, so animation costs no layout.

## GPU frames (macOS)

On macOS the CPU does not copy frames for display. The bridge copies the displayed frame on the
GPU (`FrameBlitter`, a Metal blit) into one of three IOSurfaces of its own and returns that
surface; the engine thread wraps it in a `PixelBuffer` and pushes it into the tab's Rune
`NativeSurface` (`src/engine/gpu.rs`), which the viewport draws at one texel per device pixel. No
RGBA conversion, `Pixels::set` or atlas upload is needed. Thumbnails and page edge colours come
from asynchronous Compositor snapshots, not unsynchronized reads of a backing store while
the GPU may still be drawing it. Captures follow page changes, a one-second follow-up after the
first success, a 10-second visible fallback, one-second retries until success, and tab hiding,
as for remote layers below. Each push wakes the windows, as `Pixels::set` does: without it the
page redraws only when something else, such as the pointer, does.

Why a copy: Ladybird's Compositor will not repaint a backing store whose IOSurface is still in use
by another process, and Rune keeps every surface it has drawn pinned (its bind-group cache holds
eight older ones). Handing Rune Ladybird's own surfaces starved the Compositor after about ten
frames, the number of distinct backing stores. Rune is given the bridge's three surfaces instead,
and Ladybird's go back at once. A surface is reused once Rune reports, through the `NativeSurface`
observer (`FrameTiming::completed_at`, keyed by frame serial), that it drew a newer frame. If all
three are busy the frame waits, and the engine shows it when one is released.

In runs without remote layers, the two most recently hidden pages keep full-size copies. The
engine samples older hidden pages from the retained CoreVideo buffer under a read lock, using
the actual row stride. It keeps a full-page preview at most 160 pixels on its longest side and
releases the blitter. Outstanding readers keep their own references. Returning to the page
restores its displayed frame without waiting for a new paint. This does not evict a live
CoreAnimation context or a Linux dmabuf.

Neither process waits for the GPU to finish a frame. GPU reads of an IOSurface wait for work already
scheduled to write it, the guarantee Ladybird relies on for Core Animation. So the bridge returns the
copy once it is scheduled, and it tells Ladybird the view does not read frames from CPU memory. The
Compositor then hands each frame over once its own work is scheduled, instead of polling every
millisecond until it finishes. The copy's command buffer keeps the source in use until it is done, so
the Compositor does not paint into it before then.

Frames keep their alpha as the Compositor wrote it; the CPU path forced it opaque.

`ELARIS_CPU_FRAMES=1` selects the copying path described below.

### Remote layers (macOS default)

Tabs in a window go one step further: Ladybird's Compositor shows their frames itself, as in
Ladybird's own macOS UI. The engine asks for a remote layer (`ViewCommand::HostLayer`, `set_hosts_remote_layer`), and the
Compositor commits each frame into a CoreAnimation context of its own. The tab's surface shows
that context with a `CALayerHost` (private API, looked up and checked at runtime, as Ladybird's
own macOS UI does), given to Rune with `NativeSurface::set_layer`. Rune places the layer under
its Metal layer and uses the pane's own bounds and radius for the cutout. Pane overlays keep their
rounded clip so everything Rune draws over the page stays over it. Each page frame reaches the
screen on the next refresh with no blit, no push to Rune and no redraw of the window; before, a
frame that arrived just after Rune drew waited a whole refresh, and the next one replaced it.

- Peek cards scale their page, which the layer can't follow, so a Peek page keeps the GPU
  frames above and moves to a layer once promoted to a tab.
- Headless runs also use GPU frames. Offscreen captures have no native window to host a remote
  layer, so Rune composites the page into the image along with the browser controls.
- Thumbnails and page edge colours come from Compositor snapshots (`elaris_ladybird_request_snapshot`).
  Visible tabs capture their first eligible frame after navigation, load completion or failure,
  resize, zoom, or a colour scheme or force-dark change. The first successful capture schedules
  a follow-up on a visible frame at least one second after the last attempt, so a frame from
  before the change does not leave the preview stale for 10 seconds. After that follow-up,
  refreshes wait for another change or a frame at least 10 seconds after the last attempt.
  A new change restarts this rule. Empty, failed, or dropped captures retry on a visible frame
  after one second. For copied frames the first capture after a resize waits for the
  requested size and scale. Each capture has its own generation, so a late snapshot cannot
  replace a newer preview or restore the previous layout's colours. The bridge sends at
  most 320 pixels across to Rust.
- A paint after a wheel or scrolling key also refreshes the toolbar colour and preview. If the
  previous capture is less than 200 ms old, the engine schedules one refresh for that tab at
  the end of the interval. On macOS remote layers, further wheel input pushes the capture
  back until a 120 ms pause, capped at one second since the last capture. This keeps the
  Compositor from reading back the page five times a second during continuous scrolling.
  A static page needs no further paint. The first notification can
  predate the input, so a subsequent paint permits one trailing refresh at the same rate.
  Waiting for that paint schedules no wake. A remote layer supplies no bitmap dimensions,
  so the first paint after a resize uses the same trailing check. Hiding a tab takes a final
  Compositor snapshot or, in bitmap mode, samples any pending scroll from the displayed pixels.
  Hiding, closing, navigating and layout changes cancel the old deadline.
- Rune can't blur or sample what the layer shows: an overlay's backdrop blur over the page shows
  the page sharp.
- `ELARIS_REMOTE_LAYERS=0` (development builds) goes back to the GPU frames above.

Measured with synthetic two-finger reversals on elarisbrowser.com, three interleaved runs per
row, by capturing the window: refreshes where the page did not move while the gesture did, per
seven-second gesture.

| | GPU frames | Remote layer |
|---|---|---|
| Idle | 25.3 (8.0 stall-then-jump) | 8.3 (0) |
| Full CPU load | 63.3 (44.7 stall-then-jump) | 13.7 (0) |

The holds left are refreshes for which the Compositor produced no frame.

### Linux (untested on a GPU)

Frames are shared as the dmabuf of Ladybird's own backing store, by default under Wayland and with
`ELARIS_GPU_FRAMES=1` elsewhere (`ELARIS_GPU_FRAMES=0` turns them off). The engine asks for them
before Ladybird starts (`elaris_ladybird_request_gpu_frames`), and the bridge asks the Compositor
for the layouts the desktop advertises (linear ones without that feedback), presents without CPU
memory, and returns a duplicate of the store's descriptor with its stride, offset, format and
modifier. On a desktop presenting on the proprietary NVIDIA driver, frames are shared only when that
GPU can render into and export one of the desktop's explicit tiled layouts
(`nvidia_takes_gpu_frames` in `src/engine/gpu.rs`).

**Wayland**, as Ladybird's own Linux UI does (`UI/Qt/WaylandPageSurface.cpp`): each tab's frames
go to a `wl_surface` of its own (`src/engine/wayland.rs`), on the windows' display connection in a
queue a thread of Elaris's dispatches. Rune makes it a desynchronized subsurface below the window,
at the page's place, punches that place out of its pixels, and switches the window to
premultiplied alpha with no opaque region (`NativeSurface::set_wayland_surface`). Each frame is
attached and committed as it arrives: the desktop's compositor shows it, or scans it out, with no
copy, no push to Rune and no frame of the window's. For rounded pages, opaque chrome covers the
corners of the rectangular subsurface outside Rune's cutout. Rounded pages with translucent
chrome use Rune's GPU path so page pixels can't show through the chrome. Each backing store's
`wl_buffer` is made once, asynchronously (`zwp_linux_buffer_params_v1.create`), so a dmabuf the
compositor refuses fails only that tab, which then goes back to Rune. A store stays out of Ladybird's hands until the
compositor releases its buffer. Ladybird's Compositor paints on the GPU the compositor presents
on: its main device from the default dmabuf feedback, matched to a Vulkan device by its DRM node
(`presentation_gpu_linux.cpp`).

Settings → Advanced → **Draw pages in Rune** switches live to Rune's GPU drawing path instead
of the Wayland layer. This is useful when the layer path misbehaves; both paths still use dmabuf
frames, so it does not work around a failure to import them into Rune.

**X11**, and Peek cards anywhere (they scale the page, which a subsurface can't follow): the engine
caches one Rune `DmabufBuffer` per store and pushes a `Dmabuf` per frame. Rune copies it into a
texture of its own and calls back when it has read it; until then the bridge holds the store,
since the Compositor would otherwise paint into it (`ElarisWebView::release_backing_store`). A
frame Rune replaced before drawing it is covered by the next one it read.

It needs a Ladybird built with Vulkan dmabuf images (`USE_VULKAN_DMABUF_IMAGES`, which wants
`glslangValidator`); the devcontainer image lacks it, so there the bridge reports no support and
frames are copied as before. Thumbnails and page edge colours come from Compositor snapshots,
since the CPU can't read the dmabufs. They follow the macOS capture schedule above: page changes,
a one-second follow-up after the first success, a 10-second visible fallback, one-second retries
until success, and a capture on hide. The bridge downsamples them to at most 320 pixels across
before converting and transferring RGBA.
The subsurface path has not run on real hardware.

## Measuring

`ELARIS_PERF=1 ./elaris run <url>` prints, every 5 s and per thread:

- **main** (UI): `Drawn`, the interval between frames Rune drew, and `Poll`, between polls.
  `PollWork` measures the poll callback itself and `BuildView` measures view tree construction.
- **elaris-engine**: frames shown per second; duplicate, skipped (presented but replaced before
  the engine took them) and stale frames; and n/mean/p50/p95/max for handling one batch of
  Ladybird work (`Pump`), frame interval, copy, `Pixels::set`, input to the next new frame, and
  a new viewport size to the first frame at it (`ResizeToFrame`).

Off, it costs a cached branch. The workload pages are in [`benchmarks/`](../../benchmarks): a CSS
animation, a `requestAnimationFrame` animation, a 3000-row page that scrolls itself every frame,
and an idle page. slaterlabs.dev (a Next.js site) was used with trackpad scrolling.

## Findings, in order

**1. The Ladybird build was unoptimised.** `./elaris cpp-configure` set no `CMAKE_BUILD_TYPE`, so
the bridge and every Ladybird library and helper compiled without `-O`. It now passes
`RelWithDebInfo`, as Ladybird's own Release preset does.

**2. Frame copy cost 4–6 ms per frame** on the UI thread, about a third of a 60 Hz frame. The
bridge now converts a pixel per word store instead of a byte at a time, and Rust no longer
zero-fills a frame-sized buffer before the copy overwrites it: about 1 ms now.

**3. Pumping on vsync dropped frames.** With Ladybird optimised, scrolling and JS animation
skipped frames, showing as 33 ms gaps. Ladybird's Compositor presents on the same display's vsync
that Rune polls on, so its IPC arrived at about the moment the UI thread pumped; a frame landing
just after the pump arrived a refresh later with the next one, which replaced it. A first fix
waited up to 2 ms on the UI thread for the late frame. The engine thread replaces it: it handles
each present as it arrives, so phase no longer matters, and the UI thread does not wait.

**4. Ladybird blocked the UI thread.** Startup (~130 ms, mostly waiting for helper processes), the
first pump of a load (~30 ms), the frame wait above (about 1 ms on nearly every animated frame),
and the 100 ms close grace all ran on the UI thread. All now run on the engine thread. Rune
reported these blocks in debug builds; with the engine thread it reports none.

**5. Touchpad scrolls had no gesture phase.** Elaris now passes Rune's phase and momentum to
Ladybird as ongoing, momentum or ended, as Ladybird's Qt frontend does, so a gesture stays on
one scroller and momentum is told apart from finger scrolling. With phases reported, the bridge
also turns on Ladybird's elastic overscroll on macOS (`platform_scrolls_elastically`), which needs
to know when the fingers lift.

**6. Live resizing.** The UI sends the viewport size every frame of a live resize. The engine
thread now applies only the newest size from each batch of commands, so Ladybird lays out the
size the window has now instead of working through stale ones.

On macOS, visible remote layers use Ladybird's synchronized resize protocol. The UI registers
Core Animation pre-commit and post-commit handlers before sending the size. The engine begins
the hold, applies the viewport and requests a matching frame. All panes share a single display
interval to become ready. After commit the UI posts each release to the engine thread and
allows up to 50 ms for acknowledgments. A missed deadline disables waits until the drag pauses
for four display intervals. Without commit handlers, resizes stay asynchronous.

## Results

Steady-state 5 s windows after startup, release Elaris build unless noted; "first" is the
starting point (unoptimised Ladybird, old copy), "UI-thread" is optimised Ladybird with the 2 ms
wait, "engine thread" is the current design.

| Workload | Frames/s first → UI-thread → engine thread | Skipped / 5 s | Frame interval p95 (ms) | Rune drawn / 5 s |
|---|---|---|---|---|
| CSS animation | 59.9 → 60.0 → 60.0 | 0 → 0 → 0 | 16.9 → 17.7 → 17.8 | 300 |
| JS animation | ~60 → 58.4–59.2 → 59.0 | — → 0–4 → 0 | 17.4 → 17.8 → 17.8 | 297 |
| Scrolling | ~60 → 60.0 → 60.0 | — → 0 → 0 | 17.0 → 17.7 → 21.0 | 300 |
| Scrolling, debug Elaris | ~60 → — → 60.0 | — → — → 0 | 17.0 → — → 19.0 | 300 |
| slaterlabs.dev | — → 53.6–60.0 → 56.0–60.2 | — → 0–12 → 0 | — → 17.7–32.5 → 18.8 | 300 |
| Idle | no frames; UI polled every 50 ms → UI sleeps until something changes | 0 | — | — |

Continuous resizing (the window grown and shrunk through 82 sizes, four times, by script):

| Build, page | Rune drawn / 5 s | Drawn p95 / max (ms) | New size on screen p50 / p95 / max (ms) |
|---|---|---|---|
| Release, `scroll.html` | 299 | 17.5 / 36.5 | 12.3 / 15.7 / 17.7 |
| Debug, slaterlabs.dev | 300 | 18.8 / 19.9 | 10.7 / 16.2 / 21.2 |

On the UI thread a poll now does no engine work, and copy (0.5–1.3 ms) and `Pixels::set`
(< 0.1 ms) run on the engine thread. Input reaches a new frame in about 4–13 ms, measured from
when the engine thread receives it. Quitting with ⌘Q exits cleanly in about 50 ms with no helper
processes left, five runs out of five.

## Design notes

- **Thread affinity.** Ladybird requires every call on the thread that initialised it, not the
  main thread; the engine thread is that thread. The bridge checks it on every call.
- **Shutdown.** Rune ends the process from inside its event loop, so no Elaris code runs after
  the window goes except exit handlers. Closing the window only asks the engine to close. An
  `atexit` handler then sends the close if it was not sent, and waits for the engine thread, so no
  Ladybird code runs while the process tears down Ladybird's statics; it runs before them because
  they were registered first. The wait is after the window has gone, so nothing is seen to block.
- **Rune pacing.** A `Pixels::set` alone wakes Rune, but in debug builds that drew only every
  other refresh (30 frames/s). Asking for the next frame (`Tx::wake_after(ZERO)`) while the
  engine's frame count rises keeps Rune on the display link, as the old per-frame pump did.
- **macOS compositor pacing.** Elaris passes each window's display ID and refresh rate to
  Ladybird at startup and updates them together from Rune's display link, even on moves
  between screens with the same refresh rate. The ID lets Ladybird use that display's hardware display link.
  A refresh rate alone selects Ladybird's timer scheduler, which produced recurring 33 ms
  gaps while scrolling elarisbrowser.com on a 60 Hz display.

**Rejected:**

- *Pumping between vsyncs from a timer thread* via Rune's `AppHandle::wake`. Rune paces those
  wakes to the display too, so polls stayed on vsync and it made things worse (35 frames/s).
- *Waking on Ladybird's IPC file descriptors.* `EventLoopImplementationUnix::pump` downcasts the
  installed manager to the `final` `EventLoopManagerUnix`, so a host cannot wrap it to learn the
  notifier descriptors, and the Mach port transport keeps its notify pipe private.
- *Exact display refresh times for Ladybird's frames.* CVDisplayLink runs its callback up to
  1 ms either side of its usual point, and Ladybird stamps rendering opportunities with the
  time it ran (rAF interval sd 0.53 ms). A Compositor patch taking the time from the display's
  exact refresh grid made rAF intervals regular (sd 0.07 ms). Placing frame times about 9 ms back,
  at the refresh itself, made scrolling worse: WebContent also moves its rendering time to
  `now` when input presents, so frames alternated between 26 ms and 7 ms steps. Keeping them
  at the callback's own point helped slightly when idle and hurt under CPU load. Measured
  across interleaved runs on elarisbrowser.com.
- *Running the engine thread at user-interactive QoS.* Under full CPU load, Rune repeated
  101 frames with it and 99 without, across eight interleaved runs each. The delay comes from
  Ladybird's processes, not the engine thread's relay.

## Trackpad scrolling on elarisbrowser.com

Measured on a 60 Hz MacBook display with synthetic two-finger reversals, release and debug
builds, by logging which page frame Rune drew at each refresh and each frame's content shift.

- With the machine otherwise idle, Ladybird delivered a frame every refresh and Rune drew a
  new one at every refresh, except about one in 400. Frames reach Rune halfway between its
  refreshes, so delivery has slack either way.
- The page scrolls with Lenis (`lerp: 0.1`), which cancels every wheel event and moves the
  page from `requestAnimationFrame`. Content follows the fingers with an exponential lag and
  keeps moving the old way for about 120 ms after a reversal. That is the page's behaviour.
- The remaining unevenness at speed, about ±1–2 CSS px a frame, follows Ladybird's rAF
  timestamp jitter above.
- Under full CPU load, Ladybird's frames arrive bunched and late, and Rune showed a frame twice
  and then skipped one, 5–20 times in seven seconds of scrolling. Remote layers remove that
  step (see above).
- An earlier trace with recurring 33 ms gaps inside the Compositor was recorded while
  `sample` profiled the Compositor and WebContent. Those gaps did not reproduce without it.

With a physical trackpad, frames came late on the Elaris side as well. The bridge's GPU copy waited
for completion, which queued it behind the Compositor's and Rune's GPU work: 0.5 ms typically, but up
to 12 ms when scrolling started from idle. A frame that missed Rune's next draw showed a refresh late,
then the next one skipped ahead. Measured on screen with ScreenCaptureKit (text shift between the
window's displayed frames), over nine blind, interleaved 10 s runs of two-finger reversals on the live
page, three per mode, per 100 refreshes while the text moved:

| Build | Stalls | Double steps | Step roughness (px) | Rune repeats / skips | Copies over 4 ms |
|---|---|---|---|---|---|
| Copy waits for completion | 1.67 | 0.35 | 7.34 | 1.76 / 1.42 | 2.00 |
| Copy waits for scheduling | 0.72 | 0.33 | 4.36 | 0.33 / 0.08 | 0 |
| Both stages wait for scheduling | 0.10 | 0.21 | 2.99 | 0.54 / 0.06 | 0 |

Copy time fell to 0.2 ms (p95 0.3 ms). Ladybird's own present gaps over 20 ms, which come from
WebContent and its display ticks, changed little (0.85 to 0.57 per 100 draws).

## Remaining limits

- **Ladybird stalls on heavy pages.** slaterlabs.dev pauses for 200–550 ms while it loads,
  with React errors (#425, #422) in the console. Elaris's own work in those windows is about 1 ms
  per frame; the pause is in Ladybird. Comparing with Ladybird's own browser would confirm it.
- **No partial uploads.** `Pixels::replace` replaces the whole image, and Rune's atlas copies and
  uploads it whole. Converting only Ladybird's damage rect would still need a full memory copy to
  hand Rune an owned buffer, so damage is not used. GPU texture sharing would remove the copies but
  is deliberately out of scope.
- **Copy scales with pixels.** About 1 ms for 2.5 MP; a full-screen 5K-class window would be
  around 4–6 ms, now on the engine thread rather than the UI thread.
- **Live resize can expose an edge.** Layout sends the new viewport immediately. While Ladybird
  repaints, the pane crops the previous frame at its original scale and fills exposed space
  with the sampled page background when available.

## Not verified

- The Linux GPU path is compiled (`./elaris linux-build`, and its dmabuf C++ against Ladybird's
  headers) but has never run: Docker on this Mac has no GPU or dmabuf support.
- The macOS GPU frame path is measured at 60 frames/s on `css-animation.html` and `scroll.html`, but
  colours, tearing, resizing and real trackpad feel have not been checked by eye, and it has not
  been compared against the CPU path on a heavy page.

- Visual smoothness of real trackpad scrolling beyond the user's report on slaterlabs.dev; the
  test pages are driven by script and were measured, not watched.
- Resizing by dragging the window edge (measured resizes were scripted), display-scale changes,
  and displays above 60 Hz.
- Elastic overscroll: it needs a real touchpad, so it is enabled but unmeasured.
- Comparison with Ladybird's own browser.
- Linux.

See the [memory audit](memory-audit.md) for process RSS and retained frame payload measurements.
