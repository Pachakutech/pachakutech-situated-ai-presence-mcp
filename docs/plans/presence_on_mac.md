# Presence on a Mac

27 December 2026. M0, M1, M2, M3, M4, and the M5 gate are in the tree and are not committed. The ritual list is empty, so the package stays Linux x86_64. M0.2, M1.1–M1.3, M2.1–M2.2, M3.1, M4.1–M4.2, and the ritual on his Mac are still his to run. The Mac row of [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md), turned into tickets. M0's implementation tickets are [`presence_on_mac_m0.md`](presence_on_mac_m0.md). Andrew can test this machine. Apple Silicon is `darwin` `arm64`. Intel is `darwin` `x64`. The Linux x86_64 package stays the published one until a ritual on his Mac is written down.

## Goal

A Grok, Claude Code, or Codex session on the Mac starts `presence mcp` the way this Linux session does. The daemon is a process in that login. It draws the same MakeHuman disc, points or breathes, speaks with the system voice, and retires. The jaw moves for the length of the utterance.

## Decisions

1. **The daemon stays the Rust process.** Flutter is the wrong host. A Flutter view is a widget inside an app, and Impeller owns that view's renderer. Sharing a Metal texture with a Vulkan image is a reasonable way to put a custom pass inside that app. Presence is the program the agent starts beside the desktop, and the disc has to sit over every other app. There is no Dart runtime in this port.

2. **Vulkan and Metal together means MoltenVK.** `ash::Entry::load` already loads the platform Vulkan loader. On a Mac that loader is MoltenVK's `libvulkan`, and Metal is the driver underneath the existing shaders. A renderer written in Metal is a later note. This port does not share an IOSurface with Flutter.

3. **The window copies the layer-shell split.** The disc surface today sets an empty input region: clicks pass through, the compositor blends the whole surface, and the layer takes no keyboard focus (`overlay.rs`, the disc setup above `set_keyboard_interactivity`). A mark's rectangle is the hit target. The Mac window is disc-sized, borderless, above other windows, on the display that holds the figure, with that same split. It is not a fullscreen app window.

4. **The first pixels are the shared-memory frame.** When dma-buf import is refused, the capture thread already logs `capture thread started (SHM mode, gated by session activity)`. ScreenCaptureKit writes that frame. The gaussian pass uploads it. The pixel format is named in M2.

5. **The voice is `AVSpeechSynthesizer`.** Jenny stays the Linux debug stand-in. On `darwin` the system voice speaks, and the jaw is open while `stage_talking()` is true and closed when the utterance ends. Phoneme markers and a macOS Rhubarb build are spare. The Linux path keeps Piper, Rhubarb, and `pw-play` / `paplay` / `aplay` / `ffplay`.

6. **The socket path already falls back.** With `XDG_RUNTIME_DIR` empty, the server uses `/tmp/pachakutech/presence.sock`. A Mac login can use that path. A later ticket may move it under the per-user temp directory. This one does not.

7. **The agents are local.** `grok mcp add presence -- presence mcp`, and the Claude and Codex equivalents, are the door. The browser extension is the door for a model that stays in a tab. This plan does not port the extension.

8. **The body does not change, and the package name does not either.** No retarget of the 181 locals. No folding of the rest pose. No new MCP tool. `package.json` stays `"os": ["linux"]` and `"cpu": ["x64"]` until M5's ritual is recorded. Doctor on `darwin` names the machine and does not exec `native/linux-x64/presence-daemon`. That refusal is PG7 in [`presence_as_a_plugin.md`](presence_as_a_plugin.md). This plan is the binary that comes after the refusal. When it is published, it is the same npm package the Grok plugin already names. There is no Mac-only installer and no second marketplace.

9. **Screen Recording is the permission the capture needs.** The first ScreenCaptureKit start prompts for it. A denial logs one line and the disc can still be drawn from the rest of the pipeline. The webcam is M4 and is not part of the ritual.

## M0 — The crate builds on darwin

### Goal

A Mac build does not open a Wayland socket and does not ioctl a V4L2 device.

### Decisions

`wayland-client` and the V4L2 webcam path are `cfg(target_os = "linux")`. The Mac side of that split is `cfg(target_os = "macos")`. Rust's `target_os` for these machines is `macos`; the triple still ends in `apple-darwin`. A predicate of `target_os = "darwin"` matches nothing.

The macos path has a window module that logs `mac: no display` when it cannot create the panel, and returns. M1 is that module's success path. `cargo check` on the Linux host still builds the Wayland daemon. The Mac check is `cargo check --target aarch64-apple-darwin` or `x86_64-apple-darwin` on a Mac, where the SDK exists. This Linux desk is not required to cross-compile.

`StageHub::bind` is part of the same check. It calls `eventfd` and `accept4`, which the libc crate does not provide on macos, so the listen path is cfg'd with the Wayland code. The tickets do not port the stage socket. M0a, M0b, and M0c are [`presence_on_mac_m0.md`](presence_on_mac_m0.md).

### Acceptance

- **M0.1** The Linux `cargo check` still passes, and the Wayland binds remain in the linux build.
- **M0.2** On a Mac, `cargo check` for that Mac's target finishes, and the resulting sources do not call `zwlr_layer_shell_v1` or open `/dev/video`.

### Done when

M0a, M0b, and M0c have landed. M0.1 and M0.2 pass on M0c. That commit is titled `mac: the daemon crate builds without Wayland`. M0a and M0b carry their own titles in the ticket file.

## M1 — The disc window

### Goal

The gaussian disc appears on the Mac desktop, passes clicks, and takes no keyboard focus. A mark's rectangle takes the click.

Status, 27 December 2026. The window is in the daemon tree and is not committed. On this checkout, `cargo check --manifest-path daemon/Cargo.toml --offline` passed, and the `mac_geom` tests passed. M1.1–M1.3 are still a check on his Mac. The hover row and the document arrows stay on the Wayland glass. This ticket does not draw them.

### Decisions

MoltenVK is the Vulkan loader `Entry::load` finds. The log names the device. A missing loader logs one line and exits, the same failure as a Linux machine with no Vulkan driver. The window is an `NSPanel` or a borderless `NSWindow` at a level above normal windows, disc-sized, movable to the display that holds the figure. `ignoresMouseEvents` is set on the disc. A mark window, or a region inside the panel, takes the click for that rectangle only. Keyboard focus stays with the app the person is using. The present upload is the shared-memory path.

### Acceptance

- **M1.1** On his Mac, with MoltenVK installed, a spawn shows the disc over another app's window. Clicking the desktop through the disc reaches that app. The disc takes no keyboard focus.
- **M1.2** A mark rectangle receives the click. The rest of the panel does not.
- **M1.3** With the Vulkan loader absent, the process logs one line and does not draw.

### Done when

M1.1–M1.3 pass. Commit titled `mac: a click-through window for the disc`.

## M2 — ScreenCaptureKit fills the frame

### Goal

The reader and the heat sampler consume a frame ScreenCaptureKit wrote, in the shape the SHM path already uses.

Status, 27 December 2026. The capture is in the daemon tree and is not committed. On this checkout, `cargo check --manifest-path daemon/Cargo.toml --offline` passed, and the `frame_slot` tests passed. M2.1 and M2.2 are still a check on his Mac. `mac_capture.rs` is `target_os = "macos"`, so this desk did not typecheck the ScreenCaptureKit writer.

### Decisions

The ticket names the pixel format in the log line `capture thread started (SHM mode, ...)`. A denied Screen Recording permission logs one line, and the disc from M1 still draws. The capture is the display that holds the figure.

### Acceptance

- **M2.1** With permission granted, the capture log says SHM mode and names the format, and a frame reaches the reader slot.
- **M2.2** With permission denied, one log line, no crash, and the disc from M1 remains.

### Done when

M2.1 and M2.2 pass. Commit titled `mac: screencapturekit fills the shm frame`.

## M3 — The system voice, and a jaw that moves

### Goal

A speak on `darwin` is heard in the system voice, and the jaw moves for that utterance.

Status, 27 December 2026. The system voice is in the daemon tree and is not committed. On this checkout the jaw-clock tests passed, and the Linux Piper and Rhubarb speech tests passed. M3.1 is still a check on his Mac. `mac_synth.rs` is `target_os = "macos"`, so this desk did not typecheck `AVSpeechSynthesizer`.

### Decisions

`AVSpeechSynthesizer` is the darwin speech backend. It plays. There is no `pw-play` lookup on this path. `stage_talking()` opens the jaw for the utterance and closes it at the end. The Linux backend stays Piper plus Rhubarb plus the player list. Phoneme markers are out of this ticket.

### Acceptance

- **M3.1** On the Mac, a speak is audible as the system voice, the jaw is open during the utterance, and the jaw is closed after it.
- **M3.2** A Linux build still speaks through Piper when `PRESENCE_PIPER_MODEL` is set, and still uses Rhubarb cues for the jaw.

### Done when

M3.1 and M3.2 pass. Commit titled `mac: the system voice, and a jaw that moves while talking`.

## M4 — The camera

### Goal

The webcam slot has a picture from AVFoundation.

Status, 27 December 2026. The camera is in the daemon tree and is not committed. The picture is `CameraFrame`, packed YUYV, and `OverlayGpu::upload_camera` writes it into the image the webcam shader already samples. On this checkout the `camera_frame` tests passed, and `cargo check` of the Linux daemon passed. M4.1 and M4.2 are still a check on his Mac. `mac_camera.rs` is `target_os = "macos"`, so this desk did not typecheck AVFoundation.

### Decisions

The samples fill `WebcamMsg`, or this ticket names the new message and the overlay arm that samples it, before any code lands. A missing camera permission logs one line. The ritual in M5 does not wait on this ticket.

### Acceptance

- **M4.1** With permission, the overlay samples a frame from the camera and the log names AVFoundation.
- **M4.2** With permission denied, one log line, and spawn, speak, and retire still work.

### Done when

M4.1 and M4.2 pass. Commit titled `mac: avfoundation fills the webcam slot`.

## M5 — The ritual, then the package

### Goal

The Mac binary is published only after a recorded run on his machine.

Status, 27 December 2026. The gate is in the tree and is not committed. `MAC_RITUALS` in `src/macRitual.ts` is empty. Doctor on `darwin` names the platform and the arch, and `presence daemon start` does not exec `native/linux-x64/presence-daemon`. A row that names the machine, the arch, and the four steps makes that arch launch `native/darwin-arm64` or `native/darwin-x64`. The other arch stays refused. `packageFields` of the empty list is `"os": ["linux"]` and `"cpu": ["x64"]`, which is what `package.json` still says. Linux `x64` still resolves `native/linux-x64/presence-daemon`. On this checkout the M5 tests passed, and `tsc` passed. npm was not published. The record of his Mac is still his to write, and the package gains `darwin` in that same change.

### Decisions

The record is a spawn, a point or a breath, a speak, and a retire, on the Mac he tests. Until that record exists, doctor on `darwin` keeps the PG7 refusal and does not exec the Linux ELF. After it, `native/darwin-arm64` or `native/darwin-x64` is the binary doctor launches for that machine, and `package.json` `"os"` gains `darwin`. `"cpu"` gains the arch of the machine that passed, and keeps `x64` for the Linux package. The other Mac arch stays unpublished until its own ritual.

### Acceptance

- **M5.1** Before the record, a `darwin` doctor names the platform and the arch and does not start `native/linux-x64/presence-daemon`.
- **M5.2** The record names the machine, the arch, and the four steps. After it, doctor on that arch launches the darwin binary.
- **M5.3** The Linux x86_64 package still installs and still starts the Linux daemon.

### Done when

M5.1–M5.3 pass. Commit titled `mac: publish the daemon after the ritual`.

## Order

M0a, then M0b, then M0c, then M1. M3 can land with M1, so the first thing he sees speaks. M2 before any claim that locate works on the Mac. M4 when a camera is wanted. M5 is the publish. None of these tickets vendor Jenny, port the browser extension, open a Metal renderer, or change the Linux glass.

## Out of scope

| Left out | Where it stays |
| --- | --- |
| Flutter, Impeller, a Dart host, an IOSurface shared with a Flutter view | Not this project |
| A Metal rewrite of the gaussian shaders | A later note, after MoltenVK has drawn the disc |
| Phoneme-accurate jaw, a macOS Rhubarb, shipping Jenny | Spare. [`../plugin-roadmap.md`](../plugin-roadmap.md), [`speech_packaging.md`](speech_packaging.md) |
| Android, iOS, a Linux phone image | [`migration_to_mobile_and_mac.md`](migration_to_mobile_and_mac.md) |
| The browser extension on a Mac | After this runtime exists |
| ACE, the Jetson board, folding the rest pose | Their own plans |
| `package.json` before the ritual | M5 |
