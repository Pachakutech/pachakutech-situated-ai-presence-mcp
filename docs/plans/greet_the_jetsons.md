# Greet the Jetsons

29 November 2026. Not started. Revised the same day after [`review_stage_for_ace_and_greet_the_jetsons.md`](review_stage_for_ace_and_greet_the_jetsons.md) Part 2, and again on 4 December 2026 after that review's addendum. The why and the phase order are [`meet_the_jetsons.md`](meet_the_jetsons.md). This file is the sequence of tickets. Each one names the functions that already exist, the environment variable that selects the new path, the message that must stay coherent, and the commit that lands it.

Desktop x86_64 under Hyprland stays the primary machine. A Jetson is the first new body. The MCP tools, the three sockets, and `queryScreenText`'s keys stay as they are through every ticket here. Phones and Macs are [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md). G1's directory follows arch alone, and that note is where a platform-aware directory is named. This plan does not stage those targets.

## From the 29 November review

G0 and G1 stand. G4 stands, with the three notes below. The rest is judged against the code the tickets name.

**J5 is the one stop.** `libnvinfer` is a C++ vtable. The factory that hands back an `IRuntime` is the C entry. The methods on `IRuntime`, `ICudaEngine`, and `IExecutionContext` are virtual calls, and a Rust `dlopen` of `libnvinfer.so` cannot make them. G3's loader is a board-built `libpresence_trt.so` with a C ABI. The daemon dlopens that shim and never `libnvinfer`. The shim links `libcudart`. The frame stays in the `screen-text` thread.

A peer process would isolate a CUDA crash, and it would also mean shipping the captured frame to another process. This plan still keeps the frame inside the daemon. G6 is the escalation: if the G3 ritual dies inside CUDA, the shim moves into that peer, and the peer posts a `SpotterPage` rather than receiving pixels. That promotion is not G3's first shape. [`meet_the_jetsons.md`](meet_the_jetsons.md) already calls the TensorRT helper optional and out of process. The helper stays optional until a ritual earns it.

**J1 is a real hole, and the USB camera already has the repair.** `webcam_dmabuf` exports three buffers, the present fence returns an index on the requeue channel, and a `Frame` that does not fit in the one-deep channel is `QBUF`'d at once. The capture thread never waits on the GPU. G2's socket had `started`, `frame`, and `yielded`, and no way for the daemon to give a buffer back. The peer would either write a buffer the GPU is still sampling, or block until one came free. Kind `4` (`release`) and kind `5` (the yield ack) are that requeue channel on the socket. The peer drops a sensor frame when none of the three is free. It does not overwrite an index the daemon still holds.

**J2 is a publish rule, not a fence protocol.** The peer waits until `NvBufSurfTransform` has finished, calls `NvBufSurfaceSyncForDevice` on the RGBA surface, and only then sends kind `2`. A missing sync symbol logs once and the send still happens. The wire carries no `sync_file`. The board table records whether the color tore. A tear is a later ticket.

**J3 is a silence timeout on the Argus path.** Kind `2` carries `ts_ns`, `CLOCK_MONOTONIC` in the peer after that sync. Half a second without a fresh stamp clears the current webcam index and the body samples the desktop again. The imports stay, so the next frame resumes. The USB path has no stamp and keeps today's behavior. A peer that never connected is still GJ2.4.

**J4 can leave CSI color with nothing to show, and only that.** The Vulkan line is `supports_dma_buf_import`. The capture thread's dmabuf-or-SHM choice is `supports_zero_copy_capture`, which also wants the DRM modifier extension. SHM is the desktop path when that choice is false, and it already exists. Neither line proves that an NvMap fd from `NvBufSurface` imports. Before G2's socket is exercised on the board, one RGBA `NvBufSurface` fd is imported on its own. The board table records yes or no. A no stops the zero-copy commit on that image. The one follow-up this plan allows is a CPU map of the same RGBA surface, uploaded at the present rate. CUDA/EGL interop is not that follow-up. The datagram's host tests do not wait on the row.

**J6's hitch is a measurement.** The shim enqueues on a low-priority CUDA stream and gives up the reader if `cudaStreamQuery` is still busy at 500 ms. `MIN_GAP` stays 100 ms. The board table records present-loop frame time p50 and p99, and the present rate, over one 60 s window with `PRESENCE_SCREEN_TEXT=trt` and the same window with the variable unset. A duty cycle that stretches the gap from the present loop is a later ticket, and only when those rows are filled and the TRT p99 is the one that stretched the loop. A separate process does not take TensorRT off the one GPU. The 500 ms deadline is that hang. A process death whose backtrace contains `libpresence_trt` or a CUDA frame from `trt_open` or `trt_infer` is the G6 promotion, recorded once in the same table.

**J7.** The shim opens when the `screen-text` thread starts and capture is enabled, before the first frame. `Reading.at` stays the publish instant. `ageMs` and `MAX_AGE` already mean that, and moving `at` back to the capture would age a desktop Tesseract reading by its whole `worked` time. The upload of the SHM frame is the v1 cost. A later zero-copy of the overlay's dmabuf into CUDA waits with G6.

**G4.** `place_on_capture` uses `floor` on `x, y` and `ceil` on the far edges, so a mapped box still contains the word. VIC is shared with the Argus transform. The README says the long-edge variable is for a TRT input and will hurt Tesseract on small text. GJ4.4 records the rescale time with the variable on and off. When the Argus peer is publishing in that same session, the table also records the kind `2` rate with the variable on and off. Those two cells stay empty when the peer is not on the board.

**G5 moves in front of the peer.** L4T desktop images ship GNOME. The first board hour fills the compositor rows and the Vulkan line. G2's board half waits until layer-shell and screencopy have bound, or until a ticket names the one present path that image needs. The probe is the ritual G1 already described. It is not a second compositor inside this plan.

## Read first

- `docs/plans/meet_the_jetsons.md` — the benefits and the phase order
- `docs/architecture.md` — two processes, JSON lines, nothing dense on the socket
- `daemon/src/actors/ingress/mod.rs` — `IngressFrame`, `DmabufFrame`, `FrameSource`
- `daemon/src/actors/ingress/webcam_dmabuf.rs` — the live camera, `WebcamMsg`, three buffers
- `daemon/src/actors/ingress/screen_dmabuf.rs` — GBM plus `zwlr_screencopy`, one GPU copy
- `daemon/src/screen_text.rs` — the `screen-text` thread, `ocr_frame`, `TextMemory`
- `daemon/src/overlay.rs` — layer-shell present, capture thread, `adopt_webcam`
- `daemon/src/vulkan.rs` — `import_dmabuf`, `drm_to_vk_format`, `supports_zero_copy_capture`
- `daemon/src/screen_heat.rs` — the heat field, already a compute shader
- `src/daemonBinary.ts`, `scripts/stage-daemon.mjs`, `package.json` `cpu`
- `src/locate/core.ts` — `meanConfidence` divides by 100
- `docs/plans/page_for_the_frame.md` — the full frame is `--psm 3`

## What already stands

Do not rebuild any of this, and do not move it to match the sketch in the concept plan.

- `FrameSource` returns a CPU `IngressFrame` (`width`, `height`, `rgba`). `screen_wlr` is that path. The overlay's preferred desktop capture is `screen_dmabuf`: a client GBM buffer, one compositor copy, then `VulkanContext::import_dmabuf`. The overlay starts on SHM and switches when the first dmabuf frame arrives.
- `import_dmabuf` takes one fd, one plane, and a DRM format in `drm_to_vk_format`: `XRGB8888`, `ARGB8888`, `XBGR8888`, `ABGR8888`, and `RG88` for YUYV. `modifier: 0` on the webcam path is linear.
- The camera that colors the body is `webcam_dmabuf`. It asks V4L2 for YUYV, exports three buffers with `VIDIOC_EXPBUF`, and sends `WebcamMsg::Started { width, height, stride, fds }` then `WebcamMsg::Frame(index)`. `adopt_webcam` imports those fds as `DRM_FORMAT_RG88` and refuses a stride under `width * 2`. The device is `PRESENCE_WEBCAM`, otherwise `/dev/video0`. `webcam_v4l2.rs` is the older mmap reader. Avatar color does not call it.
- Those three buffers have an owner. `note_webcam_frame` keeps one index as current and retires the previous. `flush_webcam_retire` runs after the present fence and sends the retired index on the requeue channel. The capture thread `QBUF`s it. `Frame` is `try_send` on a channel of one; a frame that does not fit is `QBUF`'d immediately. `Yielded` waits for `WEBCAM_YIELD_ACK` (`u32::MAX`) before the queue is freed. The present thread does not block on the camera.
- `IngressActor` is a CPU billboard map. The GPU upload it describes is not the live path. Appearance samples the imported desktop and webcam through `screen_patch`.
- Screen text is its own thread, named `screen-text`. It owns a `WlrScreenSource` (the SHM copy, a second Wayland connection from the overlay's dmabuf capture). It blanks the disc, writes a PPM, and runs `tesseract <ppm> <base> --psm 3 tsv`. `MIN_GAP` is 100 ms. `MAX_AGE` is 8 s. A page-mode pass on a 1920×1080 frame is on the order of a few seconds (`page_for_the_frame.md` measured 2.7 s), so the gap does not sleep between passes while the session is active. `capture_enabled` clears the book when the session hides.
- `TextMemory::publish` refuses a reading whose columns differ in length. `queryScreenText` returns `fresh`, `seq`, `engineFrame`, `engineFrameNow`, `ageMs`, `workedMs`, `width`, `height`, `text`, `x`, `y`, `w`, `h`, `conf`. Coordinates are pixels of that capture, top-left origin. Words longer than 40 characters, empty words, and words with a newline are dropped. Tesseract confidence is the 0–100 scale. `meanConfidence` divides by 100. A confidence below 0 is left out of that mean.
- The window mask (`columnsInsideViewer`) runs in the locate path, after the message is posted. A reader posts the whole capture.
- Present needs `zwlr_layer_shell_v1`. The missing-protocol error is `compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor)`. Highlights and the control row use the same protocol. Desktop capture needs `zwlr_screencopy_manager_v1` and, for the dmabuf path, `zwp_linux_dmabuf_v1`.
- The daemon dlopens Vulkan, Wayland, and GBM. `build.rs` runs host `glslangValidator` and embeds SPIR-V. There is no Cargo feature and no JetPack header in the build. `presence daemon start` runs `native/linux-x64/presence-daemon`. `package.json` declares `"cpu": ["x64"]`.
- Heat is `screen_heat.comp`, sampled on the GPU from the imported desktop. The CPU receives the cell grid after the present fence.
- Speech is an out-of-process Piper and Rhubarb. A failed Piper is logged. The daemon stays up.

## Rules every ticket inherits

1. **The agent contract is unchanged.** No new MCP tool, no new `Proposal` variant, no new key on `queryScreenText`. A frame, a dmabuf fd, and an engine file stay inside the daemon or inside a peer beside it.
2. **x86 CI stays free of JetPack.** The daemon keeps dlopening. A missing `libpresence_trt.so`, `libvpi.so`, or Argus peer logs one line and the desktop path continues. The daemon does not dlopen `libnvinfer.so` and does not link `libcudart`. No `#[cfg]` through `overlay.rs`. No new crate that links NVIDIA libraries into `presence-daemon`.
3. **Selection is environment, then the desktop default.** An unset variable is today's behavior, with no extra log line. An unknown value logs once and uses the desktop default.
4. **One published reading.** Providers share `TextMemory::publish`. Columns match. `width` and `height` are the captured frame, the same pixels `blank_disc` and the window mask use.
5. **The sampler loop stays one thread.** `screen_text::spawn(memory, enabled)` keeps that signature. Inference runs only after a capture, and only while `enabled` is true. A loaded engine does not run while the session is hidden.
6. **`MIN_GAP` and `MAX_AGE` stay.** A faster reader shortens `workedMs`. The gap is still 100 ms. The age is still 8 s.
7. **The live heat shader stays the heat field.** A later settle cue would be a new status beside that grid. These tickets do not add one.
8. **JetPack 5, 6, or 7.** That is L4T R35, R36, or R38, which is the range where `NvBufSurface` is the buffer API. The peer is compiled on the board against that board's headers, because the R38 structs differ from R35 and R36. JetPack 4 is outside this plan.

## Order

| Ticket | Lands on | Commit title |
| --- | --- | --- |
| G0 | any machine | `ingress: name the camera and the reader` |
| G1 | any machine | `package: stage an arm64 daemon beside the x64 one` |
| G5 probe | the board, before any peer | no commit while layer-shell and screencopy bind |
| G2 | host tests any time; the board after the probe | `ingress: an Argus peer fills the webcam slot` |
| G3 | mapper on any machine; the shim's board half after the probe | `screen-text: TensorRT posts the same columns` |
| G4 | scale-back on any machine; VPI on the board after the probe | `screen-text: a VPI rescale stays in the capture's pixels` |
| G6 | waits | none yet |

G1's published-tarball commit is separate and waits on the ritual. It is titled `package: publish the arm64 daemon`. The G5 probe is that same ritual's first hour. G2 does not start on a board whose compositor rows are empty.

---

## G0 — Name the camera and the reader

### Goal

The desktop daemon grows two pure selectors and one reader trait. With the environment unset, the process that starts is the one that starts today: `webcam_dmabuf` on `PRESENCE_WEBCAM` or `/dev/video0`, and `tesseract --psm 3 tsv` on the SHM frame. The overlay call `screen_text::spawn(text_memory, capture_enabled)` stays. The files stay where they are.

### Decisions that bind

1. **Selectors live beside the code they name.** `camera_choice(value: Option<&str>) -> CameraChoice` lives in `daemon/src/actors/ingress/mod.rs`. `reader_choice(value: Option<&str>) -> ReaderChoice` lives in `daemon/src/screen_text.rs`. Both take the variable's value, not a process environment, so tests pass the string.

2. **`PRESENCE_CAMERA`.** Unset, empty, `v4l2`, or any other string is `CameraChoice::V4l2`. `argus` is `CameraChoice::Argus`. The overlay match at the `webcam_dmabuf::spawn` call uses that choice. `V4l2` calls `webcam_dmabuf::spawn` as it does now. `Argus`, until G2 replaces this arm, logs one line `[webcam] argus peer is not built yet; using v4l2` and then calls the same spawn. Unset produces no line.

3. **`PRESENCE_SCREEN_TEXT`.** Unset, empty, `tesseract`, or any other string is `ReaderChoice::Tesseract`. `trt` is `ReaderChoice::Trt`. `vpi` is not a reader. The value `vpi` logs once `[screen-text] vpi rescales a frame; the reader stays tesseract` and selects Tesseract. See G4 for the variable that actually names the rescale.

4. **The reader trait is what `ocr_frame` already returns, minus the bookkeeping.**

```rust
struct WordColumns {
    text: Vec<String>,
    x: Vec<i32>,
    y: Vec<i32>,
    w: Vec<i32>,
    h: Vec<i32>,
    conf: Vec<f32>,
}

trait ScreenReader: Send {
    fn read(&mut self, frame: &IngressFrame) -> Result<WordColumns, String>;
}
```

`TesseractReader` is the body of `ocr_frame`. `spawn` still fills `seq`, `engine_frame`, `at`, `worked`, `width`, and `height`, then `publish`. The command arguments are a function `tesseract_args(ppm, base) -> Vec<String>` whose value is `ppm`, `base`, `--psm`, `3`, `tsv`. The thread still constructs the reader from `reader_choice` after it starts. `Trt`, until G3 replaces this arm, logs once `[screen-text] tensorrt reader is not built yet; using tesseract` and constructs `TesseractReader`.

5. **The sampler's capture stays `WlrScreenSource`.** G0 does not hand the overlay's dmabuf to Tesseract. The two captures stay two Wayland connections, as they are now.

6. **No compositor trait, no heat trait, no new module tree.** `screen_heat.rs` is untouched. `overlay.rs` gains the camera match and nothing else about presents.

### Acceptance

- **GJ0.1** Unset `PRESENCE_CAMERA` and `PRESENCE_SCREEN_TEXT` select `V4l2` and `Tesseract`. `argus` and `trt` select their own variants. `vpi` and any other string select the desktop default.
- **GJ0.2** `tesseract_args` is `--psm` `3` `tsv` and contains no `--dpi`.
- **GJ0.3** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` passes on x86 with no JetPack installed.
- **GJ0.4** The existing page-mode source check (`test/pageFrame.test.ts`) still sees `--psm` `3` and `tsv` in `screen_text.rs`.

### Out of scope

| Left to | What |
| --- | --- |
| G1 | The aarch64 path, doctor, the board. |
| G2 | A real Argus arm. G0's `argus` value still opens the V4L2 camera. |
| G3 | A real TensorRT arm. |
| G4 | `PRESENCE_VPI_LONG_EDGE`. |
| `page_for_the_frame.md` | `ocrRect`'s default `"6"` and the miss retry `"3"`. |
| The desktop pin | `MIN_GAP`, thread caps, `OMP_NUM_THREADS`. |

### Done when

GJ0.1–GJ0.4 pass. Commit titled `ingress: name the camera and the reader`.

---

## G1 — An arm64 binary the checkout can start

### Goal

A daemon built for `aarch64-unknown-linux-gnu` is staged at `native/linux-aarch64/presence-daemon`, and `getBundledDaemonPath` returns that path when Node is arm64. Doctor accepts a Linux arm64 machine. The published npm package stays x64 until a board has spawned, pointed, spoken, and retired.

### Decisions that bind

1. **The path follows Node's arch.** Extract the directory choice so a test can call it:

```text
daemonDir(arch) = "linux-aarch64" when arch is "arm64"
daemonDir(arch) = "linux-x64" otherwise
```

`getBundledDaemonPath` joins `native/<daemonDir(process.arch)>/presence-daemon` and keeps the current missing-file and mode errors. It does not look at the other directory.

2. **The stager takes an explicit binary and an explicit arch.** `scripts/stage-daemon.mjs` exports a pure `stagePaths({ arch, envArch, envBin })`. `envBin` (`PRESENCE_DAEMON_BIN`) is the source, otherwise `daemon/target/release/presence-daemon`. `envArch` (`PRESENCE_DAEMON_ARCH`) is `x64` or `aarch64`, otherwise `aarch64` when `arch` is `arm64`, otherwise `x64`. The destination is `native/linux-<that>/presence-daemon`. Avatar assets still copy into the sibling `assets/` directory. An unset environment on the x64 dev machine still stages `native/linux-x64`, which is what `npm run stage:daemon` does today.

3. **The cross build is host tools plus a target linker.** From the repo root, after `aarch64-linux-gnu-gcc` is installed and the target is added:

```bash
cargo build --release --manifest-path daemon/Cargo.toml --target aarch64-unknown-linux-gnu
PRESENCE_DAEMON_BIN=daemon/target/aarch64-unknown-linux-gnu/release/presence-daemon \
  PRESENCE_DAEMON_ARCH=aarch64 node scripts/stage-daemon.mjs
```

`glslangValidator` runs on the host. SPIR-V is already what the binary embeds. The build does not need a JetPack SDK, a sysroot of `libnvinfer`, or the board. `daemon/README.md` gains this as a short "aarch64" subsection under Build. `npm run build:daemon` stays the host release build.

4. **Doctor.** The Linux check passes for `linux` plus `x64`, and for `linux` plus `arm64`. The failure note is `found <platform> <arch>; the daemon runs on Linux x64 and Linux arm64`. When `/etc/nv_tegra_release` exists, doctor prints an ok line whose note is the file's first line. When the arch is arm64 and the file is absent, one warn: `no /etc/nv_tegra_release; this arm64 machine is not reporting JetPack`. An x64 machine with no such file gets neither line. Doctor does not dlopen NVIDIA libraries and does not create a Vulkan device. It prints two fixed sentences: the present path fails with `compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor)` when that protocol is missing, and the capture thread logs `[overlay] capture thread started (dmabuf mode, gated by session activity)` or the same sentence with `SHM`.

5. **`package.json` `cpu` stays `["x64"]` in this commit.** A Jetson checkout runs `node dist/cli.js` from git. npm's cpu filter applies to the published package. The tarball does not advertise arm64 while `native/linux-aarch64/presence-daemon` is absent.

6. **The board ritual is the exit, and it is written into the board table below.** Its first hour is the G5 probe: compositor name, whether `zwlr_layer_shell_v1`, `zwlr_screencopy_manager_v1`, and `zwp_linux_dmabuf_v1` bound, and the two log lines below. G2 waits on those rows. On a session where layer-shell and screencopy bound: `presence daemon start` with the staged arm64 binary, `spawn`, a point or a breathe, `speak` of one short line, `retire`. Piper and Rhubarb are whatever aarch64 binaries the operator put in the speech environment. A missing or wrong-arch Piper logs and the process stays up; the ritual still records whether audio was heard. The Vulkan line is `[vulkan] device: … | zero-copy dma_buf import: yes` or `no (falls back to a copy path once one exists)`. That `yes`/`no` is `supports_dma_buf_import` only. The capture line is `[overlay] capture thread started (dmabuf mode, gated by session activity)` or the same sentence with `SHM`, and that choice is `supports_zero_copy_capture`. A `no` on the Vulkan line leaves the desktop on SHM. It does not, by itself, choose the Argus crossing. That crossing is G2's NvMap row: one RGBA `NvBufSurface` fd, imported on the board before that peer's socket is exercised there. This ritual does not allocate the surface.

7. **Speech packaging is unchanged.** `native/linux-x64/speech/` is not copied into the arm64 tree by this ticket.

### Acceptance

- **GJ1.1** `daemonDir("arm64")` is `linux-aarch64`. `daemonDir("x64")` is `linux-x64`.
- **GJ1.2** `stagePaths` with an empty env and arch `x64` destinations `native/linux-x64/presence-daemon` from `daemon/target/release/presence-daemon`. With `PRESENCE_DAEMON_ARCH=aarch64` and `PRESENCE_DAEMON_BIN` set, the source is that bin and the destination is `native/linux-aarch64/presence-daemon`.
- **GJ1.3** Doctor's Linux check is ok for arm64, and the x64 check stays ok.
- **GJ1.4** The board table's ritual row is filled, including spawn, retire, and the capture mode line.

### Out of scope

| Left to | What |
| --- | --- |
| G1 publish | `"cpu": ["arm64"]` and shipping the binary. That commit is `package: publish the arm64 daemon`, and it waits until GJ1.4 is filled. |
| G2–G4 | Argus, TensorRT, VPI. |
| G5 | A second compositor. The ritual's first hour records whether layer-shell bound. |
| Speech | Rebuilding Piper or Rhubarb for aarch64. |

### Done when

GJ1.1–GJ1.3 pass on the dev machine. Commit titled `package: stage an arm64 daemon beside the x64 one`. GJ1.4 is a filled table, not a second code commit. The publish commit comes after that table, and only then.

---

## G2 — An Argus peer fills the webcam slot

### Goal

`PRESENCE_CAMERA=argus` colors the body from a CSI camera. A small peer on the board converts the Argus buffer to one linear RGBA dmabuf and speaks `WebcamMsg`. The daemon imports it with `import_dmabuf`. USB cameras stay on `v4l2`. MCP is unchanged.

### Decisions that bind

1. **The peer is a process, compiled on the board.** Source lives at `jetson/presence-argus/`. It is C++ against that board's JetPack headers (`NvBufSurface`, `NvBufSurfTransform`, Argus), with an `extern "C"` entry so the socket code stays plain. `npm run build:daemon` does not compile it. The daemon does not link `libargus` or `libnvbufsurface`. JetPack 4's `nvbuf_utils` is not a target.

2. **The daemon binds the socket.** Path is `PRESENCE_ARGUS_SOCKET`, otherwise the sibling `argus.sock` of `presence.sock`, mode `0600`, `SOCK_SEQPACKET`. The socket is bound only when `camera_choice` is `Argus`. One peer. The accept loop runs on a thread that forwards `WebcamMsg` into the channel `take_webcam_msg` already consumes, and that same thread is the only writer of kinds `4` and `5`. `take_webcam_msg` stays the only applier. Sends and receives use `MSG_DONTWAIT | MSG_NOSIGNAL`. A short write does not exist on this socket: the kernel delivers the datagram or returns `EAGAIN`. The present thread still only talks to the requeue channel. An `EAGAIN` on kind `4` leaves the index queued on that thread and the next turn retries it. The present loop does not wait on the peer.

3. **Wire, one datagram, little-endian, fixed size.** Magic is the four bytes `P A R G` (`u32` `0x47524150`), version `u32` `1`, kind `u32`, then `width`, `height`, `stride`, `drm_format`, `index`, `seq`, each `u32`, then `ts_ns` `u64`. Forty-four bytes. Every kind uses that layout. Unused fields are zero.

   - Kind `1`, peer to daemon. The pool is born. Three fds travel with `SCM_RIGHTS`. `index`, `seq`, and `ts_ns` are zero.
   - Kind `2`, peer to daemon. One buffer the peer has finished, synced, and will not touch until kind `4` names it. `seq` counts published frames. `ts_ns` is `clock_gettime(CLOCK_MONOTONIC)` in the peer after the sync below.
   - Kind `3`, peer to daemon. The peer is about to close. The daemon runs the existing `Yielded` path and answers with kind `5` after the imports are destroyed.
   - Kind `4`, daemon to peer. `index` is a buffer the GPU has finished, or a frame the one-deep mailbox never sampled. This is `flush_webcam_retire`'s requeue, and the immediate `QBUF` the USB path does when `try_send` returns full.
   - Kind `5`, daemon to peer. `index` is `0xFFFFFFFF`, the same value as `WEBCAM_YIELD_ACK`. The peer may free the pool after this, and only after this.

   The peer writes only a free buffer. After kind `2`, that index is in the daemon's hands. When no buffer is free, the peer drops the sensor frame, sends nothing, and does not wait. It does not write an index it has not seen in a kind `4`. The first time the pool is saturated it logs once: `[argus] no free buffer; dropping`. A later free buffer clears that latch so the next saturation can log again.

   Before kind `2` the peer waits until `NvBufSurfTransform` has completed, then calls `NvBufSurfaceSyncForDevice` on the RGBA surface. If that symbol is missing, one log line, and the kind `2` is still sent. The datagram carries no `sync_file`. A torn body in the board table is the ticket that adds one.

4. **The pixels that cross are linear RGBA.** The peer allocates an `NvBufSurface` of `NVBUF_COLOR_FORMAT_RGBA`, pitch layout, and runs `NvBufSurfTransform` from the Argus surface into it. NVIDIA's own note on this API is that 24-bit BGR is not the supported color; 32-bit RGBA is. The fd exported to the daemon is that RGBA surface, one plane, modifier linear (`0`). `drm_format` on the wire is `DRM_FORMAT_ABGR8888` (`0x34324241`), which `drm_to_vk_format` already maps to `R8G8B8A8_UNORM`. The peer sends no NV12 and no multi-plane fd.

5. **`adopt_webcam` learns the format.** `WebcamMsg::Started` gains `drm_format: u32`. `WebcamMsg::Frame` gains `seq: u32` and `ts_ns: u64`. The V4L2 sender passes `DRM_FORMAT_RG88`, `seq` `0`, `ts_ns` `0`, and the stride check stays `stride >= width * 2`. An 8888 format checks `stride >= width * 4` and imports that fourcc. The log line names the format. A format outside `drm_to_vk_format` fails the import, and the existing failure path keeps desktop color (`avatar keeps sampling the desktop`). The G2 commit has no second crossing. The first board action, once layer-shell and screencopy have bound, is one RGBA `NvBufSurface` exported as a single fd and passed to `import_dmabuf`. That program does not open `argus.sock` and does not start the sensor loop. The board table records whether the fd imported. A yes is the crossing this commit uses. A no stops this commit on that image. The follow-up ticket is one CPU map of the same RGBA surface (`NvBufSurfaceMap`), sent at no more than the present rate, uploaded the way the desktop SHM path already uploads. CUDA and EGL interop are not that ticket. GJ2.1, GJ2.2, GJ2.5, and GJ2.6 do not wait on the row.

6. **A stale Argus frame returns the body to the desktop.** `ARGUS_FRAME_TTL` is 500 ms. It applies only when `ts_ns` is non-zero. The overlay compares it with its own `CLOCK_MONOTONIC`. Older than the TTL, the current webcam index is cleared and the next patch samples the desktop. The imports stay up. One log per stall: `[webcam] argus frame older than 500ms; avatar keeps sampling the desktop`. The next kind `2` resumes color. A stamp of zero, which is every V4L2 frame, does not take this path. A single missed camera frame is about 33 ms at 30 fps and must not flash the desktop; half a second is a stalled sensor.

7. **`argus` no longer opens `/dev/video0`.** This replaces G0's fallback arm. The receiver retries the accept every 1 s while `capture_enabled` is true. Until the first `Started`, the webcam slot stays empty. `PRESENCE_CAMERA` unset or `v4l2` is the USB path, including when `/dev/video0` happens to be an Argus V4L2 shim the operator did not ask to share.

8. **`PRESENCE_WEBCAM` is the V4L2 path only.** The Argus sensor index, if the peer needs one, is `PRESENCE_ARGUS_SENSOR`, default `0`, read by the peer and not by the daemon.

### Acceptance

- **GJ2.1** A fixture datagram of kind `1` with three fds and `DRM_FORMAT_ABGR8888` becomes `WebcamMsg::Started` with that format. Kind `2` becomes `Frame` carrying `seq` and `ts_ns`. Kind `3` becomes `Yielded`. A bad magic is dropped. The datagram is 44 bytes.
- **GJ2.2** `stride_ok(RG88, width, stride)` requires `stride >= width * 2`. `stride_ok(ABGR8888, width, stride)` requires `stride >= width * 4`.
- **GJ2.3** On the board, `PRESENCE_CAMERA=argus` and the peer running, the log shows the imported buffer count and the body takes webcam color. `PRESENCE_CAMERA` unset still uses V4L2 when `/dev/video0` is a USB camera. The board table records whether that color tore.
- **GJ2.4** With the peer absent, the daemon stays up, the desktop paint continues, and one retry line is logged rather than a respawn of `webcam_dmabuf`.
- **GJ2.5** A kind `2` whose `ts_ns` is older than 500 ms clears the current webcam index. The desktop paint continues and the imports stay. A later kind `2` restores webcam color. A frame with `ts_ns` `0` does not clear.
- **GJ2.6** A pool test, compiled on the dev machine with no JetPack headers: three buffers, three kind `2` without a kind `4`, and the next sensor frame sends nothing. One kind `4` makes the next sensor frame a kind `2` again. The test does not block.

### Out of scope

| Left to | What |
| --- | --- |
| G3, G4 | The reader and the rescale. The peer does not run Tesseract or VPI. |
| Multi-plane import | `import_dmabuf` stays one plane. VIC/NvBufSurfTransform does the convert. |
| `webcam_v4l2.rs` | Still unused for avatar color. |
| A `sync_file` on kind `2` | Only if GJ2.3 records tearing. |
| The CPU-map crossing | Only if the NvMap row is no. CUDA and EGL interop stay out either way. |
| DeepStream | G6. |

### Done when

GJ2.1, GJ2.2, GJ2.5, and GJ2.6 pass on the dev machine. GJ2.3 and GJ2.4 are recorded from the board. The G5 probe rows are already filled. Commit titled `ingress: an Argus peer fills the webcam slot`.

---

## G3 — TensorRT posts the same columns

### Goal

`PRESENCE_SCREEN_TEXT=trt` fills `TextMemory` with words in the captured frame's pixels. The tour's matcher, the window mask, and `highlight-and-speak` read them as they read a Tesseract message. The engine file is the operator's, built on the board. CI tests the mapper with arrays.

### Decisions that bind

1. **The loader fills one struct. The mapper is pure.**

```rust
struct SpotterPage {
    frame_w: u32,
    frame_h: u32,
    net_w: u32,
    net_h: u32,
    boxes: Vec<[f32; 4]>, // x, y, w, h in network pixels, top-left
    scores: Vec<f32>,     // 0..1
    label_ids: Vec<Vec<i32>>,
}
fn words_from_spotter(page: &SpotterPage, alphabet: &[String]) -> WordColumns
```

A box maps with `round(value * frame / net)` per edge, using the frame size as the destination. `Reading.width` and `Reading.height` stay `frame_w` and `frame_h`, even when the network ran on a smaller image. Score `s` becomes confidence `s * 100`. A score outside `[0, 1]` becomes `-1`. Empty text, text longer than 40 characters, and a non-positive box are dropped. Id `0` is padding and is not a character. Any other id indexes `alphabet[id - 1]`. An id past the alphabet drops that word.

2. **The alphabet sits beside the engine.** `PRESENCE_TRT_ALPHABET` is a UTF-8 file, one character per line, line 1 meaning id 1. `PRESENCE_TRT_CTC=1` collapses repeated ids and drops id `0` as the blank before the alphabet lookup. Unset, the ids are already decoded and the mapper does not collapse them.

3. **The daemon calls a C shim, and the shim calls TensorRT.** Source lives at `jetson/presence-trt/`. It is C++ against that board's TensorRT and CUDA headers, compiled on the board into `libpresence_trt.so`. `npm run build:daemon` does not build it. The daemon dlopens `PRESENCE_TRT_LIB`, otherwise `libpresence_trt.so`. It does not dlopen `libnvinfer.so` or `libnvinfer.so.10`. Every `trt_*` call runs on the `screen-text` thread.

```c
int trt_open(const char *engine, char *err, size_t err_len);
int trt_input_size(uint32_t *h, uint32_t *w);
/* 0 ok, 1 deadline, negative failure. boxes is max_n*4 floats.
   label_ids is max_n*max_l int32s. */
int trt_infer(const uint8_t *rgba, uint32_t frame_w, uint32_t frame_h,
              float *boxes, float *scores, int32_t *label_ids,
              uint32_t max_n, uint32_t max_l, uint32_t *n, uint32_t *l);
void trt_close(void);
```

The daemon passes `max_n` 256 and `max_l` 40. The shim owns the CUDA stream. It creates that stream with `cudaStreamCreateWithPriority` at the low end of `cudaDeviceGetStreamPriorityRange` (the less urgent end). `trt_infer` uploads the RGBA frame, enqueues, and polls `cudaStreamQuery`. Still busy at `PRESENCE_TRT_DEADLINE_MS` (default 500) returns `1`. The daemon logs once and swaps in `TesseractReader` for the life of the process. It does not call `trt_infer` again. A missing library, a missing engine, a missing binding, or a missing alphabet does the same swap. The engine path is `PRESENCE_TRT_ENGINE`. Unset, the `trt` choice logs once and uses Tesseract, which replaces G0's "not built yet" line with this permanent fallback.

4. **Binding names the shim looks up.** Input `images`, float `1×3×H×W`, RGB, 0–1. Outputs `boxes` float `[N, 4]`, `scores` float `[N]`, `label_ids` int32 `[N, L]`. `H` and `W` come from `trt_input_size`, not from a constant in the daemon. The alphabet and the CTC collapse stay in `words_from_spotter`. The shim returns raw ids.

5. **The input image is the `IngressFrame` the sampler just captured,** after `blank_disc`. The shim uploads it. G3 does not read the overlay's dmabuf and does not call Argus. A second Tesseract pass is not added beside a successful TRT read. The SHM upload is the v1 cost. A zero-copy of the overlay dmabuf into CUDA waits with G6.

6. **`trt_open` runs when the `screen-text` thread starts and `enabled` is already true,** before the first capture. A failure there is the same permanent fallback, so the first reading is Tesseract rather than a multi-second deserialize on the first pass. While `enabled` is false the loop does not call `trt_infer`. `trt_close` runs when the thread drops the reader.

7. **`Reading.at` stays the publish instant.** `worked` stays the pass duration, capture included, which is what the loop already stores. `ageMs` and `MAX_AGE` keep that meaning on the desktop path. G3 does not move `at` back to the capture.

8. **No weights in the git tree.** CI's fixture is a `SpotterPage` and an alphabet slice. The first real engine's binding dump, if it differs from the names above, is a one-function change in the shim. The mapper tests stay. DLA is an engine-build choice (`trtexec` on the board). The daemon has no device flag for it.

9. **A hang stays in-process. A fatal frame promotes the shim.** `PRESENCE_TRT_DEADLINE_MS` retires the reader onto `TesseractReader` and the daemon keeps running. G6 is the next shape when the process dies and a backtrace of that death contains a frame in `libpresence_trt`, or a CUDA frame reached from `trt_open` or `trt_infer`. The peer then posts a `SpotterPage` (the arrays above, not a frame). The board table records that death once. G3 does not build the peer socket after seeing it. `MIN_GAP` stays 100 ms. The present-loop rows are p50, p99, and the present rate, each over one 60 s window with `PRESENCE_SCREEN_TEXT=trt` and one 60 s window with the variable unset. A later ticket may add a TRT-only floor between passes when those rows are filled and the TRT p99 is the one that stretched the present loop. That ticket is not a change to the Tesseract gap.

### Acceptance

- **GJ3.1** A page with net size half the frame maps a box `(10, 20, 30, 8)` to `(20, 40, 60, 16)`. Confidence `0.87` becomes `87`. A 41-character word is dropped. Id `0` contributes no character.
- **GJ3.2** With `PRESENCE_TRT_CTC=1`, ids `8 8 0 3` and alphabet `h e l o` become the word of ids `8` then `3` (`h` then `l` for that fixture).
- **GJ3.3** An uneven mapper result is still refused by `publish`.
- **GJ3.4** On the board, with the engine and the alphabet set, a `queryScreenText` of a page that Tesseract can read returns a coherent message whose `width` and `height` are the capture, and whose `workedMs` is logged. The engine line appears before the first word line. With the library absent, the same daemon logs the fallback and the Tesseract line continues. The board table records present-loop p50, p99, and rate for a 60 s window on this reader, and the same three for a 60 s window on Tesseract.
- **GJ3.5** A reader that returns the deadline failure is retired. The next capture publishes through `TesseractReader`, and `trt_infer` is not called again.

### Out of scope

| Left to | What |
| --- | --- |
| G4 | Rescale before the reader. G3 sees the captured frame. |
| A shipped model | Training, ONNX export, `trtexec`. The operator builds the engine for that board's compute capability. DLA is that build, not a daemon flag. |
| `ocrRect` | The crop path in `src/locate/run.ts` stays Tesseract. |
| Thread caps | `OMP_NUM_THREADS` on the Tesseract fallback. |
| A present-loop duty cycle | Only if the board table says the layer hitched. `MIN_GAP` stays 100 ms in this ticket. |
| G6 | The peer promotion, if a CUDA fault kills the daemon. Also the overlay-dmabuf upload. DeepStream posts into the same columns. |

### Done when

GJ3.1–GJ3.3 and GJ3.5 pass on the dev machine. GJ3.4 is recorded from the board. Commit titled `screen-text: TensorRT posts the same columns`.

---

## G4 — A VPI rescale stays in the capture's pixels

### Goal

`PRESENCE_VPI_LONG_EDGE` scales the sampler's frame on the VIC before the reader runs. The published boxes are in the original capture. The reader is still whoever G0 and G3 selected. VPI does not emit words.

### Decisions that bind

1. **The variable is a pixel count.** `PRESENCE_VPI_LONG_EDGE` unset, empty, or not an integer is off, and the frame is unchanged. A value below 16 or above 16384 is off (VIC's documented rescale range starts at 16 and ends at 16384). The long edge of the capture becomes that value. The short edge keeps aspect, rounds to an even number, and is raised to 16 when the round falls under it.

2. **Scale-back is one function, used for every reader.**

```rust
fn place_on_capture(words: WordColumns, capture_w, capture_h, seen_w, seen_h) -> WordColumns
```

For a word at `(x, y, w, h)` the mapped box is

```text
x'     = floor(x * capture_w / seen_w)
y'     = floor(y * capture_h / seen_h)
right  = ceil((x + w) * capture_w / seen_w)
bottom = ceil((y + h) * capture_h / seen_h)
w'     = right - x'
h'     = bottom - y'
```

Integer form, with `a = x * capture_w` and `b = seen_w` (and the same for `y`): `floor` is `a / b`, and `ceil` is `(a + b - 1) / b`. The reading's `width` and `height` are the capture. When the long-edge variable is off, `seen` equals `capture` and the function is the identity. `blank_disc` runs on the capture before the scale, so the disc rectangle stays in capture pixels. The mapped box contains the word.

3. **The call is `vpiSubmitRescale`.** Header `vpi/algo/Rescale.h`. Backend `VPI_BACKEND_VIC`, interpolation `VPI_INTERP_LINEAR`, border `VPI_BORDER_ZERO`, flags `0`, then `vpiStreamSync`. The stream is created once on the screen-text thread. dlopen `libvpi.so`. A missing library, or a VIC submit that fails, logs once and the original frame is what the reader sees for the rest of the process. The CUDA backend is the retry inside that same failure, one further log line `[screen-text] vic rescale refused; using vpi cuda`. A CUDA failure uses the original frame. There is no third rescale.

4. **`PRESENCE_SCREEN_TEXT=vpi` stays the G0 warning.** It does not enable this path. The long-edge variable does.

5. **Tests use a CPU stand-in of the geometry.** `scaled_size(1920, 1080, 960)` is `(960, 540)`. `place_on_capture` of a word at `(10, 10, 20, 8)` on a half-size image returns `(20, 20, 40, 16)` on a `1920×1080` reading. A word at `(1, 1, 1, 1)` on a `100×100` image placed onto `1920×1080` returns `(19, 10, 20, 12)`: `floor(19.2)`, `ceil(38.4) - 19`, `floor(10.8)`, `ceil(21.6) - 10`. The VPI submit itself is the board record.

6. **VIC is the Argus peer's engine too.** `NvBufSurfTransform` in G2 and this rescale share it. The CUDA fallback log stays the prominent one (`[screen-text] vic rescale refused; using vpi cuda`), because that retry spends the GPU the VIC path was avoiding. `daemon/README.md` gains one sentence: `PRESENCE_VPI_LONG_EDGE` is for a TensorRT input, and it will hurt Tesseract on small text. The variable stays off unless set, and it still applies to whichever reader G0 selected. When the Argus peer is publishing during the board session, the table records the kind `2` rate with the long-edge variable off and with it on, over the same sort of window as the rescale times. A peer that is not on the board leaves those two cells empty.

### Acceptance

- **GJ4.1** `scaled_size` matches the even-short-edge rule, and a long edge of `8` or `20000` leaves the size unchanged.
- **GJ4.2** `place_on_capture` maps the half-scale fixture and the `100×100` fixture above, and it is the identity when the sizes match.
- **GJ4.3** `publish` still sees `width` and `height` equal to the capture after a scaled read.
- **GJ4.4** On the board, with the variable set and `libvpi.so` present, the log shows one rescale line and a coherent `queryScreenText`. The board table records the pass time with the variable on and with it off. When the Argus peer is publishing in that session, the same table records the kind `2` rate for each of those two settings. With the library absent, the reader still posts and one fallback line is logged.

### Out of scope

| Left to | What |
| --- | --- |
| Other VPI algorithms | Denoise, optical flow, a settle detector. |
| `screen_heat.comp` | The heat field. |
| The overlay capture | This rescale is the screen-text thread only. The 10 Hz present path is untouched. |
| `MIN_GAP` | Still 100 ms. |

### Done when

GJ4.1–GJ4.3 pass on the dev machine. GJ4.4 is recorded from the board. Commit titled `screen-text: a VPI rescale stays in the capture's pixels`.

---

## G5 — The compositor, before a peer is written

### Goal

Record which compositor the board actually runs, in the first hour of the G1 ritual, before G2's peer is written. While that compositor advertises `zwlr_layer_shell_v1` and `zwlr_screencopy_manager_v1`, the present path stays `overlay.rs`. A second backend is a later ticket, written from the table, and it is not started here. L4T desktop images ship GNOME, so this hour is allowed to end with an empty spawn row and a named follow-up. That outcome is the probe working.

### Decisions that bind

1. **Fill the compositor rows during the G1 ritual, before G2.** The fields are the device, the first line of `/etc/nv_tegra_release`, the compositor and its version, whether `zwlr_layer_shell_v1`, `zwlr_screencopy_manager_v1`, and `zwp_linux_dmabuf_v1` bound, the Vulkan line, and the capture-thread mode line. Spawn, point, speak, and retire follow only when those two protocols bound.

2. **A wlroots session closes G5 with no daemon change.** Doctor's G1 sentences already name the missing-protocol error. G2 may start.

3. **Any other session is a new ticket, and G2's board half waits on it.** That ticket names one present path and one capture path for that image. Candidates that are real on Jetson desktops, and which this file does not implement, are a portal screencast (PipeWire) plus an agreed overlay, or a DRM/KMS embed with no layer-shell. The ticket says which one the image needs. It does not add both. Peer source can still be written on the dev machine. The board acceptance of G2, G3, and G4 waits until a present path exists, because a body that cannot be seen cannot show CSI color or a hitch.

### Acceptance

- **GJ5.1** The compositor rows of the board table are filled, including the Vulkan line and the capture mode line.
- **GJ5.2** If layer-shell and screencopy bound, the ticket closes with no commit past G1's doctor lines.

### Out of scope

A GNOME shell, a portal backend, and a DRM present, until the table says the board needs one of them. The probe does not itself add one.

---

## G6 — A perception peer, when a model wants one

The desktop size bar and the compute budget for this peer are [`perception_peer.md`](perception_peer.md). DeepStream, or a Platform Services graph, can wait. When it is written, it is a peer. It posts a `WordColumns` (or boxes that the G3 mapper already turns into one) through the same `publish` rules: equal columns, capture pixels, confidence on the 0–100 scale, the 40-character cap. It does not open `presence.sock`, it does not spawn a presence, and it does not own the layer-shell surface. The same peer is where `libpresence_trt.so` moves when a G3 death leaves a backtrace frame in that library or in CUDA from `trt_open` or `trt_infer`. The board table records that death once. A later upload may take the overlay's dmabuf into CUDA from this peer. No commit title until the model and the socket it writes are named.

---

## Board

Filled by the G1 ritual. Empty cells mean that ticket's board half has not happened.

| Field | Value |
| --- | --- |
| Date | |
| Device | |
| `/etc/nv_tegra_release` | |
| Compositor | |
| `zwlr_layer_shell_v1` | |
| `zwlr_screencopy_manager_v1` | |
| `zwp_linux_dmabuf_v1` | |
| `[vulkan] device` line | |
| Capture log line | |
| Spawn / point / speak / retire | |
| Audio heard | |
| Argus color tore | |
| NvMap RGBA fd imports | |
| Present frame p50, TRT off, 60 s | |
| Present frame p99, TRT off, 60 s | |
| Present rate, TRT off, 60 s | |
| Present frame p50, TRT on, 60 s | |
| Present frame p99, TRT on, 60 s | |
| Present rate, TRT on, 60 s | |
| Present hitch with TRT | |
| Shim death (CUDA or `libpresence_trt` frame) | |
| Rescale ms, variable off | |
| Rescale ms, variable on | |
| Kind 2 rate, long edge off | |
| Kind 2 rate, long edge on | |

## Done when this plan is done

G0 through G4 have their commits. The board table is filled. G5 is closed or replaced by a ticket that names one compositor, and that answer landed before G2's board half. G6 is still waiting. The x86 desktop, with the new variables unset, captures, reads, and presents as it did before G0.
