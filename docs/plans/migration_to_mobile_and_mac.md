# Migration to mobile, and to Mac

5 December 2026. Not started. An exploration beside [`greet_the_jetsons.md`](greet_the_jetsons.md). The Jetson tickets stay as they are. This note does not stage a binary, does not change `package.json` `"cpu"`, and does not add a compositor trait to G0.

26 December 2026. The test order is [`../plugin-roadmap.md`](../plugin-roadmap.md). Andrew can test a Mac, Android, and iOS, and he will target a Mac first. He expects the Mac port to be tractable and the Android and iOS ports easier than the distance below. This note stays the list of what those ports still name.

## The question

G1 chooses the bundled daemon from Node's arch alone:

```text
daemonDir(arch) = "linux-aarch64" when arch is "arm64"
daemonDir(arch) = "linux-x64" otherwise
```

That formula is right for a glibc Linux machine. A phone and a Mac report the same `arm64`. The chip is not the platform. What has to be named is the operating system, the Rust target, and whether the glass is still `overlay.rs`.

## What a processor shows up as

`process.arch` is `arm64` for 64-bit ARM and `arm` for 32-bit ARM. `process.platform` is a property of the Node binary, not of the SoC. Upstream Node uses `android` when that binary was built for Android. It has no `ios` value. The Rust targets are the ones a later directory would have to match.

| Machine | `process.platform` | `process.arch` | Rust target | What G1's formula does |
| --- | --- | --- | --- | --- |
| Jetson, and any other glibc Linux aarch64 | `linux` | `arm64` | `aarch64-unknown-linux-gnu` | Stages and runs `native/linux-aarch64` |
| Linux on a phone SoC, a Pi, an Ampere server | `linux` | `arm64` | `aarch64-unknown-linux-gnu` | The same binary. Doctor warns: `no /etc/nv_tegra_release; this arm64 machine is not reporting JetPack` |
| Android, Node built for Android | `android` | `arm64` | `aarch64-linux-android` | Doctor's Linux check fails (`found android arm64`). `daemonDir` still returns `linux-aarch64` |
| Mac, Apple Silicon | `darwin` | `arm64` | `aarch64-apple-darwin` | Doctor fails (`found darwin arm64`). `daemonDir` still returns `linux-aarch64` |
| Mac, Intel | `darwin` | `x64` | `x86_64-apple-darwin` | Doctor fails. `daemonDir` returns `linux-x64`, a Linux ELF |
| iOS | none in upstream Node | `arm64` if a runtime reports it | `aarch64-apple-ios` | Outside both checks |
| 32-bit ARM | `linux` or `android` | `arm` | `armv7`… | `daemonDir` falls through to `linux-x64` |

Doctor is the safer of the two G1 checks. It requires `linux`. The directory helper is the one that would hand a Mac or an Android Node a Linux path. A later `daemonDir(platform, arch)` is the repair, and it belongs with the first non-Linux target, not inside G1.

## What already travels

The agent contract is the part built to be shared. The MCP tools, `presence.sock`, `command.sock`, `sidecar.sock`, the word columns, the tour, and the stage datagrams describe the room. They do not name Wayland. `meet_the_jetsons.md` says the Jetson work forces seams around ingress and perception that a later platform reuses. G0 is that seam for two producers:

- `PRESENCE_CAMERA` selects a camera. The live one is `webcam_dmabuf`, V4L2, three buffers, `WebcamMsg`.
- `PRESENCE_SCREEN_TEXT` selects a reader. The live one is Tesseract over a frame. A reader posts columns. The window mask runs after the post.

A new camera is a neighbor when it can fill that webcam slot, or a named slot beside it, and the overlay still samples the same image. A new reader is a neighbor when it posts the same columns. The SHM screencopy path is the frame shape a platform can fill when it has no dma-buf: `overlay.rs` already logs `capture thread started (SHM)` when zero-copy is refused. Pixels in, columns out. That boundary is the extensible one.

## What is still the Linux glass

`overlay.rs` binds `zwlr_layer_shell_v1`, `zwlr_screencopy_manager_v1`, and, on the dmabuf path, `zwp_linux_dmabuf_v1`. The missing layer-shell error is `compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor)`. Doctor looks for `WAYLAND_DISPLAY`. `daemon/Cargo.toml` links `wayland-client` and `wayland-protocols-wlr`. `import_dmabuf` is a Linux dma-buf import. G0's decision is that this epic adds no compositor trait. `meet_the_jetsons.md` Phase 4 is where a `CompositorBackend` was left for later, and G5 is the probe that records whether those three protocols bound.

So a machine can share the Jetson binary and still need a new present path. A glibc phone image is that machine. It is `linux` plus `arm64`, the G1 warning fires, there is no Argus and no `nv_tegra_release`, and the spawn row stays empty until some compositor advertises the protocols or a later ticket names another surface. The camera can still be V4L2 when `/dev/video0` exists. The reader can still be Tesseract when some capture fills the SHM frame. The body on the glass is the open part.

Android, iOS, and Mac do not reach that probe. The binary is another target, and the surface is another API. They are a new body that can speak the same sockets.

## Mobile

Two rows, kept apart.

**A Linux userspace on the phone's chip.** Same Rust target as the Jetson. Same G1 package. The distinguishing line is the doctor warning, plus the compositor probe. Phosh, a GNOME mobile image, and a full desktop image on the same SoC differ only in whether `zwlr_layer_shell_v1` and `zwlr_screencopy_manager_v1` bind. G5 already says an image that does not bind them ends as an empty spawn row and one later present-path ticket. That ticket is the mobile-Linux migration. It is a neighbor of G5, not a neighbor of G2. Argus, TensorRT, and VPI stay on the board that has them.

**The phone's own OS.** Android's Node reports `android`. The loader is bionic, so `aarch64-unknown-linux-gnu` does not start. The camera API is Camera2 or the NDK, not `VIDIOC_EXPBUF`. Capture of the glass is a projection inside the app, not `zwlr_screencopy`. The present surface is one the app owns. iOS is further out: no upstream `process.platform`, an app sandbox, AVFoundation, and ReplayKit or the screen-capture entitlement. A daemon that today is a process beside the compositor has to say whether on a phone it is still a process or a library inside the app. That choice decides the socket path and who is allowed to read the screen. Until it is written down, there is no directory name and no commit title.

The messages those targets would speak are the ones the desktop daemon speaks. The 181 joint locals, the heat grid, and the aim box do not grow a phone-specific field.

## Mac

Apple Silicon is `darwin` and `arm64`. Intel is `darwin` and `x64`. Both fail G1's doctor, which is the right refusal. Both would be mis-pathed by `daemonDir(arch)`. The directory that belongs to them, when a ticket exists, is `darwin-arm64` and `darwin-x64`, beside `linux-x64` and `linux-aarch64`. `package.json` `"cpu"` stays `["x64"]` until a Mac has spawned, pointed, spoken, and retired, the same gate the Jetson tarball uses.

The process model is the closer part. A user session, a filesystem socket, and a long-running daemon still fit. Tesseract still reads a frame that is bytes. Piper is already an external binary in the speech environment; a Mac build is that same arrangement, and the Linux `rhubarb` binary is not assumed to run.

The glass is the far part. There is no Wayland on macOS. Capture is ScreenCaptureKit. The camera is AVFoundation. A borderless window holds the disc. The tickets are [`presence_on_mac.md`](presence_on_mac.md): the daemon stays the Rust process, MoltenVK runs the existing Vulkan shaders, and Flutter is not the host. M0, the compile split, is in the daemon tree and ticketed in [`presence_on_mac_m0.md`](presence_on_mac_m0.md). M1, the disc window, M2, the ScreenCaptureKit frame, M3, the system voice, and M4, the AVFoundation camera, are in the daemon tree too. The M5 gate is in the tree as well. None of them is committed. The camera picture is `CameraFrame`, and `OverlayGpu::upload_camera` is the arm that samples it. `MAC_RITUALS` is empty, so `package.json` stays `"os": ["linux"]` and `"cpu": ["x64"]`, and doctor on `darwin` does not start the Linux ELF. After a row names that arch, doctor launches `native/darwin-arm64` or `native/darwin-x64`. M0.2, M1.1–M1.3, M2.1–M2.2, M3.1, M4.1–M4.2, and the ritual itself are still a check on his Mac. The swapchain and the looking-glass draw live in `overlay_gpu.rs`. The Wayland layer shell stays in `overlay.rs`. The cfg predicate on the Mac side is `target_os = "macos"`.

## What a later ticket names before it has a title

1. `daemonDir(platform, arch)`, with the Linux pairs behaving as G1 specifies. M5's `launchFor` is the darwin half: an empty `MAC_RITUALS` refuses, and a recorded arch launches `native/darwin-<arch>`. `android` is still absent. `arm` stays a refusal, with the doctor's note naming the platform and the arch it found.
2. The present surface, in the way G5 names the three Wayland protocols. One sentence that says what is created, and the log line when it cannot be.
3. The capture that fills the frame the reader already consumes, including the pixel format and whether the copy is the SHM shape.
4. The camera message. Either it is `WebcamMsg`, or the ticket names the new one and the overlay arm that samples it.
5. For a phone OS, process or library. That choice comes before a socket path.
6. A ritual of spawn, point or breathe, speak, and retire, recorded before any publish. The desktop x64 package is unchanged until then.

The desktop texture, the ACE joint map, and the Jetson board table are other plans. A Mac or a phone does not fold the legs of the rest pose, and it does not retarget the 181 locals.

## Out of scope

| Left where it is | What |
| --- | --- |
| G0–G6 | Camera and reader names, the arm64 Linux directory, Argus, TensorRT, VPI, the compositor probe. |
| `package.json` | `"cpu": ["x64"]` until a board ritual, and until a Mac ritual after that. |
| G0's refusal | No compositor trait in the Jetson epic. |
| iOS | No directory and no Node platform string until a host exists. |
| This note | No commit title. |

## Done when this note is done

A later request turns one row into tickets. The Linux-phone row becomes a present-path ticket after G5's probe. The Mac row starts at `daemonDir(platform, arch)` and a surface. The Android row starts when process-or-library is chosen. Until then the desktop daemon and the Jetson plan stay the bodies we have.
