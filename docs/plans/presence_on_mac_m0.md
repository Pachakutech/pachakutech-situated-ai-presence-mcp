# M0 — the crate builds on a Mac

27 December 2026. In the tree, not committed. Linux `cargo check --manifest-path daemon/Cargo.toml --offline` passed again after M1. M0.2 is still `cargo check --target` for his Mac's triple, on that Mac. Implementation tickets for M0 of [`presence_on_mac.md`](presence_on_mac.md). M1 has replaced the success path of `mac_window::open`. `mac: no display` is the line when the panel cannot be created. M2 through M5 stay in that file. The tickets in this file stop at the compile split.

The milestone acceptance is still M0.1 and M0.2. M0c is the ticket that meets them. M0a and M0b keep the Linux check green on the way there.

## Read first

- [`presence_on_mac.md`](presence_on_mac.md) — M0's goal and the two acceptance lines
- `daemon/Cargo.toml` — `wayland-client`, `wayland-protocols`, `wayland-protocols-wlr`, `wayland-backend`
- `daemon/src/main.rs` — `Overlay::connect`, then `VulkanContext::init_for_wayland`
- `daemon/src/actors/ingress/mod.rs` — the four capture modules, and the shared frame types
- `daemon/src/screen_text.rs` — `spawn` owns a `WlrScreenSource`
- `daemon/src/stage.rs` — `StageHub::bind` (`eventfd`, `accept4`, `SOCK_SEQPACKET`, `MSG_NOSIGNAL`)
- `daemon/build.rs` — `glslangValidator` runs on every check

## Rules every ticket inherits

1. The Linux glass stays the Linux glass. `overlay.rs`, `overlay/row_surface.rs`, `overlay/arrow_surface.rs`, `screen_wlr.rs`, `screen_dmabuf.rs`, `webcam_dmabuf.rs`, and `webcam_v4l2.rs` are not rewritten. A `#[cfg]` belongs on the `mod` line that pulls the file in.
2. The split is `target_os`, not a Cargo feature. Linux always compiles the Wayland binds. A feature the Linux build could turn off would fail M0.1.
3. Rust's `target_os` for this machine is `macos`. The triple is `aarch64-apple-darwin` or `x86_64-apple-darwin`. `cfg(target_os = "darwin")` matches nothing, and it is not the predicate.
4. `IngressFrame`, `DmabufFrame`, `FrameSource`, and the `DRM_FORMAT_*` constants stay in `ingress/mod.rs` and stay compiled on both targets. `vulkan.rs` keeps using them. `init_for_wayland` stays in `vulkan.rs`. The macos path does not call it.
5. `avatar-debug` in `main` stays in front of the split and stays available on both targets. It does not open a display.
6. This Linux desk does not cross-compile. `cargo check --manifest-path daemon/Cargo.toml` here is the Linux gate. It typechecks. It does not install over `native/linux-x64/presence-daemon`, and it does not restart a running daemon.
7. The Mac gate is `cargo check --target aarch64-apple-darwin` or `cargo check --target x86_64-apple-darwin`, on the Mac, for the triple that machine builds. The Apple SDK for that triple is installed. `glslangValidator` is on `PATH`, the same build-time requirement `daemon/build.rs` already has on Linux. A missing `glslangValidator` is that requirement, and these tickets do not vendor a shader compiler.
8. No new crate. No `objc`, no Cocoa, no MoltenVK lookup, no ScreenCaptureKit, no AVFoundation, no change to `package.json`.

## M0a — Wayland and V4L2 compile only on Linux

### Goal

The Wayland crates, the layer-shell files, and the V4L2 modules are part of the Linux build only. Shared frame types stay where `vulkan.rs` can see them.

### Decisions

Move these four dependencies out of `[dependencies]` and into `[target.'cfg(target_os = "linux")'.dependencies]`, with the same versions and features they have now:

- `wayland-client`
- `wayland-protocols-wlr`
- `wayland-protocols`
- `wayland-backend`

`libc`, `ash`, `libloading`, `serde`, `serde_json`, and `sha2` stay in `[dependencies]`. `cargo check` on Linux refreshes `daemon/Cargo.lock`. That lock change belongs in this commit.

In `daemon/src/main.rs`, the module line is:

```rust
#[cfg(target_os = "linux")]
mod overlay;
```

In `daemon/src/actors/ingress/mod.rs`, these four lines gain `#[cfg(target_os = "linux")]`:

- `pub mod screen_dmabuf`
- `pub mod screen_wlr`
- `pub mod webcam_dmabuf`
- `pub mod webcam_v4l2`

`screen_wlr.rs` also calls `libc::memfd_create`, which the libc crate does not provide on macos. That is a second reason the module is cfg'd, beside Wayland. The file itself is not edited.

`screen_text.rs` is compiled on both targets, and today it imports `WlrScreenSource` at the top of the file. That import, and `spawn`, are `#[cfg(target_os = "linux")]`. The only caller of `spawn` is `overlay::run`, which is already inside the cfg'd overlay module. `TextMemory`, the OCR helpers, and `FrameSource` stay uncfg'd. The test that searches the source text for the string `pub fn spawn` still finds it.

No other file outside `overlay.rs` and `screen_text.rs` names those four modules. `vulkan.rs` names `DmabufFrame` and the DRM constants only.

### Acceptance

| ID | What M0a has to show |
|---|---|
| M0a.1 | Linux `cargo check --manifest-path daemon/Cargo.toml` passes |
| M0a.2 | The four Wayland crates appear only under the linux target table in `daemon/Cargo.toml` |
| M0a.3 | `rg -n 'zwlr_layer_shell_v1\|/dev/video' daemon/src` hits only `overlay.rs`, `overlay/row_surface.rs`, `overlay/arrow_surface.rs`, `webcam_dmabuf.rs`, and `webcam_v4l2.rs` |
| M0a.4 | `screen_text.rs` no longer names `WlrScreenSource` outside a `target_os = "linux"` cfg |

M0a does not make the macos check pass. `main` still names `Overlay`, and `stage.rs` still names `eventfd`. Those are M0c and M0b.

### Out of scope

The stage listen, the macos window module, any edit inside the seven glass files, a Cargo feature flag.

### Done when

M0a.1 through M0a.4 pass. Commit title: `mac: keep wayland and v4l2 on linux`.

## M0b — the stage listen compiles only on Linux

### Goal

`cargo check` for macos can compile `stage.rs`. The Linux stage socket still binds, and the datagram text is unchanged.

### Decisions

`StageHub::bind` calls `libc::eventfd` with `EFD_CLOEXEC | EFD_NONBLOCK`, and the listen thread calls `accept4`. `bind_seqpacket` uses `SOCK_SEQPACKET`. `send_datagram` uses `MSG_NOSIGNAL`. The libc crate keeps those symbols on Linux. A macos check fails while the functions that contain them are compiled.

These functions are `#[cfg(target_os = "linux")]`:

- `StageHub::bind`
- `bind_seqpacket`
- `send_datagram`
- `serve`
- `accept_one`
- `send_face`
- `send_heat`

`StageHub::off`, `store`, `wake`, `Drop`, `stage_line`, `face_line`, `stage_choice`, and `open_from_env`'s off path stay compiled on both targets. `wake` writes a byte only when the fd is non-negative. The off hub stores `-1` and never calls `eventfd`. `libc::write` and `libc::close` exist on macos.

`open_from_env` keeps today's branch for an unset, empty, or off value, including `unpublished_notice`, and that branch returns `StageHub::off()` on both targets. The bind branch is `#[cfg(target_os = "linux")]` and is the code that is there today. On macos, when `stage_choice` is `On`, the function logs

```text
[stage] mac: not bound
```

and returns `StageHub::off()`. It does not create a socket.

The test module at the bottom of `stage.rs` calls `StageHub::bind`, `send_datagram`, and `overlay::publish_stage`. Its attribute becomes `#[cfg(all(test, target_os = "linux"))]`. On Linux that is the same set of tests as today. `cargo check` does not compile tests; the cfg is what keeps a later macos `cargo test` from compiling a listen path that is not there.

The PSTG and PSTF bytes, the 10 Hz gate, and the JSON object shape are untouched.

### Acceptance

| ID | What M0b has to show |
|---|---|
| M0b.1 | Linux `cargo check --manifest-path daemon/Cargo.toml` passes |
| M0b.2 | `eventfd`, `accept4`, `SOCK_SEQPACKET`, and `MSG_NOSIGNAL` in `daemon/src/stage.rs` sit inside `target_os = "linux"` functions, or inside the linux test module |
| M0b.3 | On macos, `open_from_env` returns `StageHub::off()` and does not call `bind`. A value that selects On logs `[stage] mac: not bound`. An unset value logs nothing from this path |

### Out of scope

A macos `SOCK_SEQPACKET` stand-in, a change to the stage line, editing `overlay.rs`, the window module.

### Done when

M0b.1 through M0b.3 pass. Commit title: `mac: the stage listen stays on linux`.

## M0c — macos main logs `mac: no display` and returns

### Goal

The macos check finishes. The binary's display path on that target is the stub window module. The Linux process still connects to Wayland.

### Decisions

New file `daemon/src/mac_window.rs`, compiled only on macos:

```rust
#[cfg(target_os = "macos")]
mod mac_window;
```

`open` prints `mac: no display` to stderr and returns. It does not create an `NSWindow` or an `NSPanel`. M1 replaces this function. The log line is that string, with no extra prefix.

M1 has since replaced that success path in the tree. When the panel cannot be created, `open` still prints that same line and returns. The table below is the M0 record.

In `main`, the `avatar-debug` branch stays where it is and stays shared. Everything after that return moves into `fn run_desktop()`, marked `#[cfg(target_os = "linux")]`. The `use` lines for `Overlay`, `OverlayGpu`, and `VulkanContext` move with it. The statements inside `run_desktop` are the statements that are in `main` today, in the same order. `main` calls `run_desktop()` on Linux.

On macos, after the avatar-debug branch, `main` calls `mac_window::open()` and returns. The process exit status is 0. It does not call `Overlay::connect`, `VulkanContext::init_for_wayland`, `screen_text::spawn`, or `webcam_dmabuf`. It does not open the presence socket. Sockets, Vulkan, and the disc are M1.

`monotonic_ns` and the socket-path helpers stay on `main`'s module. `screen_text.rs` and `stage.rs` use them, and they compile on macos (`CLOCK_MONOTONIC` and `clock_gettime` are there).

### Acceptance

| ID | What M0c has to show |
|---|---|
| M0.1 | Linux `cargo check --manifest-path daemon/Cargo.toml` passes, and `run_desktop` still calls `Overlay::connect` and `VulkanContext::init_for_wayland` |
| M0.2 | On the Mac, `cargo check --target <that machine's triple>` finishes. The sources that check compiles do not call `zwlr_layer_shell_v1` or open `/dev/video`. `mac_window::open` is the display path, and its log line is `mac: no display` |

The record for M0.2 names the triple, `aarch64-apple-darwin` or `x86_64-apple-darwin`. This Linux checkout is not that record.

### Out of scope

MoltenVK, an `NSPanel`, ScreenCaptureKit, the system voice, the camera, doctor, `package.json`, starting `presence.sock` on macos.

### Done when

M0.1 and M0.2 pass. Commit title: `mac: the daemon crate builds without Wayland`.

## Order

M0a, then M0b, then M0c. M1 starts from M0c's stub. Each of these three leaves the Linux `cargo check` green.
