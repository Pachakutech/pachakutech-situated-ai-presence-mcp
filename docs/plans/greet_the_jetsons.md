# Greet the Jetsons

29 November 2026. Not started. The why and the phase order are [`meet_the_jetsons.md`](meet_the_jetsons.md). This file is the sequence of tickets. Each one names the functions that already exist, the environment variable that selects the new path, the message that must stay coherent, and the commit that lands it.

Desktop x86_64 under Hyprland stays the primary machine. A Jetson is the first new body. The MCP tools, the three sockets, and `queryScreenText`'s keys stay as they are through every ticket here.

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
2. **x86 CI stays free of JetPack.** The daemon keeps dlopening. A missing `libnvinfer.so`, `libvpi.so`, or Argus peer logs one line and the desktop path continues. No `#[cfg]` through `overlay.rs`. No new crate that links NVIDIA libraries into `presence-daemon`.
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
| G1 | any machine, then one board ritual | `package: stage an arm64 daemon beside the x64 one` |
| G2 | the board, peer source in-repo | `ingress: an Argus peer fills the webcam slot` |
| G3 | any machine for the mapper; the engine on the board | `screen-text: TensorRT posts the same columns` |
| G4 | any machine for the scale-back; VPI on the board | `screen-text: a VPI rescale stays in the capture's pixels` |
| G5 | after the board table | no commit while the board speaks layer-shell |
| G6 | waits | none yet |

G1's published-tarball commit is separate and waits on the ritual. It is titled `package: publish the arm64 daemon`.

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

4. **Doctor.** The Linux check passes for `linux` plus `x64`, and for `linux` plus `arm64`. The failure note is `found <platform> <arch>; the daemon runs on Linux x64 and Linux arm64`. When `/etc/nv_tegra_release` exists, doctor prints an ok line whose note is the file's first line. When the arch is arm64 and the file is absent, one warn: `no /etc/nv_tegra_release; this arm64 machine is not reporting JetPack`. An x64 machine with no such file gets neither line. Doctor does not dlopen NVIDIA libraries and does not create a Vulkan device. It prints two fixed sentences: the present path fails with `compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor)` when that protocol is missing, and the capture thread logs `[overlay] capture thread started (dmabuf mode` or `SHM mode`.

5. **`package.json` `cpu` stays `["x64"]` in this commit.** A Jetson checkout runs `node dist/cli.js` from git. npm's cpu filter applies to the published package. The tarball does not advertise arm64 while `native/linux-aarch64/presence-daemon` is absent.

6. **The board ritual is the exit, and it is written into the board table below.** On a wlroots session (Hyprland, or Weston built with `zwlr_layer_shell_v1` and `zwlr_screencopy_manager_v1`): `presence daemon start` with the staged arm64 binary, `spawn`, a point or a breathe, `speak` of one short line, `retire`. Piper and Rhubarb are whatever aarch64 binaries the operator put in the speech environment. A missing or wrong-arch Piper logs and the process stays up; the ritual still records whether audio was heard. The log lines to keep are the layer-shell size line, `[vulkan] device: … | zero-copy dma_buf import: yes` (or `no`), and `[overlay] capture thread started (dmabuf mode` or `SHM mode)`.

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
| G5 | A second compositor. The ritual runs on wlroots. |
| Speech | Rebuilding Piper or Rhubarb for aarch64. |

### Done when

GJ1.1–GJ1.3 pass on the dev machine. Commit titled `package: stage an arm64 daemon beside the x64 one`. GJ1.4 is a filled table, not a second code commit. The publish commit comes after that table, and only then.

---

## G2 — An Argus peer fills the webcam slot

### Goal

`PRESENCE_CAMERA=argus` colors the body from a CSI camera. A small peer on the board converts the Argus buffer to one linear RGBA dmabuf and speaks `WebcamMsg`. The daemon imports it with `import_dmabuf`. USB cameras stay on `v4l2`. MCP is unchanged.

### Decisions that bind

1. **The peer is a process, compiled on the board.** Source lives at `jetson/presence-argus/`. It is C++ against that board's JetPack headers (`NvBufSurface`, `NvBufSurfTransform`, Argus), with an `extern "C"` entry so the socket code stays plain. `npm run build:daemon` does not compile it. The daemon does not link `libargus` or `libnvbufsurface`. JetPack 4's `nvbuf_utils` is not a target.

2. **The daemon binds the socket.** Path is `PRESENCE_ARGUS_SOCKET`, otherwise the sibling `argus.sock` of `presence.sock`, mode `0600`. The socket is bound only when `camera_choice` is `Argus`. One peer. The accept loop runs on a thread that forwards `WebcamMsg` into the channel `take_webcam_msg` already consumes. `take_webcam_msg` stays the only applier.

3. **Wire, one datagram, little-endian.** Magic `PARG`, version `1`. Then `kind` (`1` started, `2` frame, `3` yielded), `width`, `height`, `stride`, `drm_format`, `index`, all `u32`. Kind `1` carries the buffer fds with `SCM_RIGHTS`, three of them, matching the V4L2 pool of three. Kind `2` is a buffer index the peer has finished writing. Kind `3` means the peer is about to close, and the daemon answers by waiting the present fence the way `WebcamMsg::Yielded` already does.

4. **The pixels that cross are linear RGBA.** The peer allocates an `NvBufSurface` of `NVBUF_COLOR_FORMAT_RGBA`, pitch layout, and runs `NvBufSurfTransform` from the Argus surface into it. NVIDIA's own note on this API is that 24-bit BGR is not the supported color; 32-bit RGBA is. The fd exported to the daemon is that RGBA surface, one plane, modifier linear (`0`). `drm_format` on the wire is `DRM_FORMAT_ABGR8888` (`0x34324241`), which `drm_to_vk_format` already maps to `R8G8B8A8_UNORM`. The peer sends no NV12 and no multi-plane fd.

5. **`adopt_webcam` learns the format.** `WebcamMsg::Started` gains `drm_format: u32`. The V4L2 sender passes `DRM_FORMAT_RG88` and the stride check stays `stride >= width * 2`. An 8888 format checks `stride >= width * 4` and imports that fourcc. The log line names the format. A format outside `drm_to_vk_format` fails the import, and the existing failure path keeps desktop color (`avatar keeps sampling the desktop`). There is no CPU copy fallback.

6. **`argus` no longer opens `/dev/video0`.** This replaces G0's fallback arm. The receiver retries the accept every 1 s while `capture_enabled` is true. Until the first `Started`, the webcam slot stays empty. `PRESENCE_CAMERA` unset or `v4l2` is the USB path, including when `/dev/video0` happens to be an Argus V4L2 shim the operator did not ask to share.

7. **`PRESENCE_WEBCAM` is the V4L2 path only.** The Argus sensor index, if the peer needs one, is `PRESENCE_ARGUS_SENSOR`, default `0`, read by the peer and not by the daemon.

### Acceptance

- **GJ2.1** A fixture datagram of kind `1` with three fds and `DRM_FORMAT_ABGR8888` becomes `WebcamMsg::Started` with that format. Kind `2` becomes `Frame`. Kind `3` becomes `Yielded`. A bad magic is dropped.
- **GJ2.2** `stride_ok(RG88, width, stride)` requires `stride >= width * 2`. `stride_ok(ABGR8888, width, stride)` requires `stride >= width * 4`.
- **GJ2.3** On the board, `PRESENCE_CAMERA=argus` and the peer running, the log shows the imported buffer count and the body takes webcam color. `PRESENCE_CAMERA` unset still uses V4L2 when `/dev/video0` is a USB camera.
- **GJ2.4** With the peer absent, the daemon stays up, the desktop paint continues, and one retry line is logged rather than a respawn of `webcam_dmabuf`.

### Out of scope

| Left to | What |
| --- | --- |
| G3, G4 | The reader and the rescale. The peer does not run Tesseract or VPI. |
| Multi-plane import | `import_dmabuf` stays one plane. VIC/NvBufSurfTransform does the convert. |
| `webcam_v4l2.rs` | Still unused for avatar color. |
| DeepStream | G6. |

### Done when

GJ2.1 and GJ2.2 pass on the dev machine. GJ2.3 and GJ2.4 are recorded from the board. Commit titled `ingress: an Argus peer fills the webcam slot`.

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

3. **Binding names the loader looks up.** Input `images`, float `1×3×H×W`, RGB, 0–1. Outputs `boxes` float `[N, 4]`, `scores` float `[N]`, `label_ids` int32 `[N, L]`. `H` and `W` come from the engine, not from a constant in the daemon. A missing binding, a missing alphabet, or a failed dlopen logs once and the thread swaps in `TesseractReader` for the life of the process. It does not retry the library every frame.

4. **dlopen order.** `libnvinfer.so`, then `libnvinfer.so.10`. The engine path is `PRESENCE_TRT_ENGINE`. Unset, the `trt` choice logs once and uses Tesseract, which replaces G0's "not built yet" line with this permanent fallback.

5. **The input image is the `IngressFrame` the sampler just captured,** after `blank_disc`. The provider uploads it. G3 does not read the overlay's dmabuf and does not call Argus. A second Tesseract pass is not added beside a successful TRT read.

6. **The context is created on the first `trt` read and kept.** Destruction happens when the thread drops the reader. While `enabled` is false the loop does not call `read`.

7. **No weights in the git tree.** CI's fixture is a `SpotterPage` and an alphabet slice. The first real engine's binding dump, if it differs from the names above, is a one-function change in the loader. The mapper tests stay.

### Acceptance

- **GJ3.1** A page with net size half the frame maps a box `(10, 20, 30, 8)` to `(20, 40, 60, 16)`. Confidence `0.87` becomes `87`. A 41-character word is dropped. Id `0` contributes no character.
- **GJ3.2** With `PRESENCE_TRT_CTC=1`, ids `8 8 0 3` and alphabet `h e l o` become the word of ids `8` then `3` (`h` then `l` for that fixture).
- **GJ3.3** An uneven mapper result is still refused by `publish`.
- **GJ3.4** On the board, with the engine and the alphabet set, a `queryScreenText` of a page that Tesseract can read returns a coherent message whose `width` and `height` are the capture, and whose `workedMs` is logged. With the library absent, the same daemon logs the fallback and the Tesseract line continues.

### Out of scope

| Left to | What |
| --- | --- |
| G4 | Rescale before the reader. G3 sees the captured frame. |
| A shipped model | Training, ONNX export, `trtexec`. The operator builds the engine for that board's compute capability. |
| `ocrRect` | The crop path in `src/locate/run.ts` stays Tesseract. |
| Thread caps | `OMP_NUM_THREADS` on the Tesseract fallback. |
| G6 | A DeepStream peer posting into the same columns. |

### Done when

GJ3.1–GJ3.3 pass on the dev machine. GJ3.4 is recorded from the board. Commit titled `screen-text: TensorRT posts the same columns`.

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

Each edge maps with `round(value * capture / seen)`. The reading's `width` and `height` are the capture. When the long-edge variable is off, `seen` equals `capture` and the function is the identity. `blank_disc` runs on the capture before the scale, so the disc rectangle stays in capture pixels.

3. **The call is `vpiSubmitRescale`.** Header `vpi/algo/Rescale.h`. Backend `VPI_BACKEND_VIC`, interpolation `VPI_INTERP_LINEAR`, border `VPI_BORDER_ZERO`, flags `0`, then `vpiStreamSync`. The stream is created once on the screen-text thread. dlopen `libvpi.so`. A missing library, or a VIC submit that fails, logs once and the original frame is what the reader sees for the rest of the process. The CUDA backend is the retry inside that same failure, one further log line `[screen-text] vic rescale refused; using vpi cuda`. A CUDA failure uses the original frame. There is no third rescale.

4. **`PRESENCE_SCREEN_TEXT=vpi` stays the G0 warning.** It does not enable this path. The long-edge variable does.

5. **Tests use a CPU stand-in of the geometry.** `scaled_size(1920, 1080, 960)` is `(960, 540)`. `place_on_capture` of a word at `(10, 10, 20, 8)` on a half-size image returns `(20, 20, 40, 16)` on a `1920×1080` reading. The VPI submit itself is the board record.

### Acceptance

- **GJ4.1** `scaled_size` matches the even-short-edge rule, and a long edge of `8` or `20000` leaves the size unchanged.
- **GJ4.2** `place_on_capture` maps the half-scale fixture above, and it is the identity when the sizes match.
- **GJ4.3** `publish` still sees `width` and `height` equal to the capture after a scaled read.
- **GJ4.4** On the board, with the variable set and `libvpi.so` present, the log shows one rescale line and a coherent `queryScreenText`. With the library absent, the reader still posts and one fallback line is logged.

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

## G5 — The compositor, after the board has a name

### Goal

Record which compositor the board actually runs. While that compositor advertises `zwlr_layer_shell_v1` and `zwlr_screencopy_manager_v1`, the present path stays `overlay.rs`. A second backend is a later ticket, written from the table, and it is not started here.

### Decisions that bind

1. **Fill the board table during the G1 ritual.** The fields are the device, the first line of `/etc/nv_tegra_release`, the compositor and its version, whether `zwlr_layer_shell_v1`, `zwlr_screencopy_manager_v1`, and `zwp_linux_dmabuf_v1` bound, and the capture-thread mode line.

2. **A wlroots session closes G5 with no daemon change.** Doctor's G1 sentences already name the missing-protocol error.

3. **Any other session is a new ticket.** That ticket names one present path and one capture path for that image. Candidates that are real on Jetson desktops, and which this file does not implement, are a portal screencast (PipeWire) plus an agreed overlay, or a DRM/KMS embed with no layer-shell. The ticket says which one the image needs. It does not add both.

### Acceptance

- **GJ5.1** The board table is filled.
- **GJ5.2** If the protocols bound, the ticket closes with no commit past G1's doctor lines.

### Out of scope

A GNOME shell, a portal backend, and a DRM present, until the table says the board needs one of them.

---

## G6 — A perception peer, when a model wants one

DeepStream, or a Platform Services graph, can wait. When it is written, it is a peer. It posts a `WordColumns` (or boxes that the G3 mapper already turns into one) through the same `publish` rules: equal columns, capture pixels, confidence on the 0–100 scale, the 40-character cap. It does not open `presence.sock`, it does not spawn a presence, and it does not own the layer-shell surface. No commit title until the model and the socket it writes are named.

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

## Done when this plan is done

G0 through G4 have their commits. The board table is filled. G5 is closed or replaced by a ticket that names one compositor. G6 is still waiting. The x86 desktop, with the new variables unset, captures, reads, and presents as it did before G0.
