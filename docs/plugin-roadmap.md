# Where a presence can stand

26 December 2026. Package `@pachakutech/presence-mcp` `0.9.4`. This is the page a plugin launch can quote. The tickets stay in [`plans/presence_as_a_plugin.md`](plans/presence_as_a_plugin.md). What a later port still has to name stays in [`plans/migration_to_mobile_and_mac.md`](plans/migration_to_mobile_and_mac.md).

## Rules of the road
A platform is **available** only after a recorded spawn, a point or a breath, speech, and a retire on that machine. **Planned** means the map names it and the current package will not start the Linux x86_64 daemon there. Andrew can test a Mac, Android, and iOS. The first machine he will target is a Mac. He expects that port to be tractable, and the Android and iOS ports to be easier than the distance in the migration note.

## What already travels

The agent contract does not name Wayland. These are the same on every platform:

| Piece | Today |
| --- | --- |
| Tools | Nineteen. `spawnPresence` takes no mesh and no joint names. |
| Sockets | `presence.sock`, `command.sock`, `sidecar.sock`. With `PRESENCE_STAGE=1` or `json`, `stage.sock` carries `PSTG` and `PSTF`. The stage line does not name the compositor. |
| Socket path | `$XDG_RUNTIME_DIR/pachakutech/presence.sock`, or `/tmp/pachakutech/presence.sock` when that variable is empty (`src/daemonClient.ts`). |
| Body | The MakeHuman proxy: 181 joints, clips `Breathe` and `Point`, jaw on the skin. A Mac or a phone does not retarget those locals and does not fold the rest pose. |
| Reader slot | A reader posts the word columns. The live reader is Tesseract over a frame. `PRESENCE_SCREEN_TEXT=off` is the spelling the plugin asks for, still a ticket (PG3). |
| Camera slot | `PRESENCE_CAMERA`. The live camera is V4L2, three dma-buf buffers, `WebcamMsg`. |
| Frame when dma-buf is refused | The overlay already logs `capture thread started (SHM)`. Pixels in, columns out. That is the frame a new capture can fill. |
| Voice | On this desktop, external and debug-only. The daemon reads `PRESENCE_PIPER_MODEL`, `PRESENCE_RHUBARB_BIN`, and `PATH` once, at start. Mac, iOS, and Android use the platform speech library. The jaw bar on those platforms is motion for the length of the utterance. |

The published package is narrower than that contract. `package.json` says `"os": ["linux"]` and `"cpu": ["x64"]`. `presence doctor` warns unless it finds `linux` and `x64`, and the warning string is `found ${platform} ${arch}; this package's daemon is Linux x86_64 only`. It also wants Node 18 or newer, the bundled ELF at `native/linux-x64/presence-daemon`, `WAYLAND_DISPLAY`, and `/dev/dri/renderD128`. A webcam row is a warning. The ELF is gitignored. A clone of the repository has the mesh and does not have the daemon.

`daemon/Cargo.toml` links Vulkan through `ash`, which dlopens `libvulkan.so` at runtime, and the Wayland crates the same way. The file says those crates compile on a machine with no compositor and fail when the process actually runs. The webcam path is `ioctl` on `/dev/videoN`. The present path binds `zwlr_layer_shell_v1`, `zwlr_screencopy_manager_v1`, and, on the dma-buf path, `zwp_linux_dmabuf_v1`. The missing layer-shell error is `compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor)`.

Speech playback tries `pw-play`, then `paplay`, then `aplay -q`, then `ffplay`. `PRESENCE_AUDIO_PLAYER` replaces that list. A missing player logs `animating silently` and the jaw can still move.

## Platforms

| Platform | What the runtime reports | Status | Voice on that machine | Who tests, and when |
| --- | --- | --- | --- | --- |
| Any agent at this Linux x86_64 Wayland UI | `linux` `x64`. Hyprland is the compositor the daemon was built against. Vulkan via the render node. | **Available.** Grok (the plugin), Claude (the same folder), Codex (`presence setup codex`), and a frontier model in the browser (the extension, BR1–BR4). One body. | Debug stand-in: the person supplies Piper and Rhubarb. Jenny is that stand-in, not the product voice. | This desktop. Already recorded. |
| Mac, Apple Silicon and Intel | `darwin` `arm64`, or `darwin` `x64`. Doctor fails both, which is the right refusal. There is no Wayland. | **Next, and the first port.** A user session, a filesystem socket, and a long-running daemon still fit. The `/tmp` socket fallback is already the path when `XDG_RUNTIME_DIR` is empty. The first body uses the shared-memory upload the Linux path already proved. Capture is ScreenCaptureKit, or the older display stream. The camera is AVFoundation. A borderless window holds the disc: click-through, z-order, and which display owns the figure. MoltenVK can be the Vulkan device. Metal is a later renderer. | `AVSpeechSynthesizer`, the system voice. The jaw moves for the length of the utterance. A macOS Rhubarb build is spare accuracy. Playback is whatever `PRESENCE_AUDIO_PLAYER` names. | Andrew. He targets a Mac first. He expects the port to be tractable. |
| Android | Node built for Android reports `android` `arm64`. The loader is bionic, so `aarch64-unknown-linux-gnu` does not start. | **After the Mac.** The messages are the desktop messages. The 181 locals, the heat grid, and the aim box gain no phone field. Camera is Camera2 or the NDK, filling `WebcamMsg` or a named sibling. Capture of the glass is inside the app. The present surface is one the app owns. The open choice is whether the daemon stays a process beside the app or becomes a library inside it. That choice sets the socket path and who may read the screen. | The platform `TextToSpeech` engine. The jaw moves for the length of the utterance. No phoneme match. | Andrew, on hardware he has. He expects this to be easier than the migration note reads, because the contract above is the body of the work. |
| iOS | Upstream Node has no `ios` value for `process.platform`. The Rust target, when a ticket exists, is `aarch64-apple-ios`. | **After Android.** Same messages and the same joint locals. The app sandbox, AVFoundation, and ReplayKit or the screen-capture entitlement are the capture and the camera. Process or library is the same choice as Android, and it is the choice that has to be written down before a directory name. | `AVSpeechSynthesizer`, the system voice. The same jaw bar as Android. Phoneme markers are spare accuracy. | Andrew, on hardware he has. Same estimate as Android. |
| glibc Linux arm64, including a Jetson | `linux` `arm64`. Rust target `aarch64-unknown-linux-gnu`. | **Planned.** The board table in [`plans/greet_the_jetsons.md`](plans/greet_the_jetsons.md) is empty. This plugin epic only teaches doctor to name the machine and to leave the x86_64 ELF unstarted. The binary waits on a board. | Piper’s arm64 Linux binary is the one upstream already publishes. Rhubarb on that machine is a build the person supplies. | Whoever has the board. Not this plugin’s launch. |
| A Linux image on a phone SoC | `linux` `arm64`, and no `/etc/nv_tegra_release`. Same Rust target as the Jetson. | **Planned.** Phosh, a GNOME mobile image, and a desktop image on that chip differ by whether `zwlr_layer_shell_v1` and `zwlr_screencopy_manager_v1` bind. A miss is an empty spawn row and a later present-path ticket. It is a neighbor of the Jetson compositor probe. | The Linux arm64 voice row. | After a compositor on that image is named. |
| A desktop compositor without layer-shell | `linux`, and the compositor does not advertise `zwlr_layer_shell_v1`. GNOME and KDE are this row. | **Planned.** Nothing in the tree binds a portal capture or another overlay. | The Linux voice row for that arch. | A later ticket. |
| ACE, on the stage line | The same runtime as the desktop. `stage.sock` is a room, not an operating system. | **A second room.** AO0–AO5 have landed. The Kit table is empty. AO6 has not started. The Gaussian on the layer shell stays the desktop body. How the character file is chosen is [`ace-avatar.md`](ace-avatar.md). | The desktop debug voice stays Piper. The stage peer does not synthesize speech. | This desktop, for the publisher. Kit, when a machine has it. |

## The voice on a platform without Piper

Jenny, the Piper file this desk uses, is a debug stand-in. The voice on a Mac, an iPhone, or an Android phone is that platform's own speech library. The jaw does not have to match each phoneme to a viseme. A jaw that moves for the length of the utterance is enough, and that is the bar Android sets.

Piper and Rhubarb stay the debug path on this Linux desktop. The published Piper binaries are Linux. Rhubarb 1.14.0 publishes Windows, macOS, and Linux builds, and no Android or iOS build. The sampler today moves the jaw only from Rhubarb's cue list: letters A–H and X, each with a start and an end, mapped by `shape_target` in `daemon/src/speech/faceanim.rs`. With no cues the jaw stays shut. `stage_talking()` is already true for the length of the utterance. Driving the jaw from that bool, open while it is true and closed when the utterance ends, meets the bar. The viseme names are spare.

The libraries below were checked on 26 December 2026. The ones that speak meet the bar. The ones that emit phonemes or visemes are finer than the bar.

| Library | Where it runs | Voice | What it tells the mouth |
| --- | --- | --- | --- |
| `AVSpeechSynthesizer` | macOS 14 and iOS 17, the same class. It writes PCM, and `AVSpeechSynthesisMarker` carries a phoneme string plus a byte offset into that buffer. | The system voice, or a Personal Voice. Not the Jenny file. | Phonemes with times. A map from those strings onto A–H replaces Rhubarb on Apple platforms. |
| `android.speech.tts.TextToSpeech` | Android, API 26 and later for the timing callback. | Whatever engine the phone has installed. | `onRangeStart` is a character range and a frame index, and only when that engine supplies it. No phoneme and no viseme. |
| speech-dispatcher | Linux. | Usually espeak-ng. Piper remains the better voice on this desktop. | Marks and words. No visemes. |
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | Linux, macOS x64 and arm64, Android, iOS arm64. Apache-2.0, C API, in-process. | The Piper `.onnx` files, Jenny included, plus its `tokens` and `espeak-ng-data`. This replaces the Piper binary. It does not link the GPL Piper program. | Nothing. Synthesis returns audio. Its forced-alignment path is a separate model and is word times, not mouth shapes. |
| Rhubarb, built from source | Upstream builds are Windows, macOS, and Linux. The phonetic recognizer is the one this daemon runs. A phone build is not published. | It does not speak. It reads a wav. | The cue list we already parse. |
| Oculus LipSync | A native library for Windows, macOS, and Android. Meta's native package last updated May 2021, and it is treated as retired. No Linux build and no iOS build. The license is the Oculus Audio license. | It does not speak. It reads audio. | The 15 visemes whose names are already in `shape_target`. |

Mac, iOS, and Android each speak with the system library, and the jaw moves while the utterance plays. Apple's phoneme markers and a Mac build of Rhubarb are spare accuracy on top of that. sherpa-onnx is how the debug `.onnx` could speak in-process on those machines, and the ports do not wait on it. Linux keeps Piper and Rhubarb for debugging. [`plans/speech_packaging.md`](plans/speech_packaging.md) stays the packaging of that debug pair.

## What each new port names

The migration note’s list is the whole of the port. A Mac ticket and a phone ticket each say:

1. The directory of the binary: `darwin-arm64` and `darwin-x64` beside `linux-x64`. `android` and `ios` wait until process-or-library is chosen. `package.json` `"cpu"` stays `["x64"]` until a Mac has spawned, pointed, spoken, and retired. The desktop package is unchanged until then.
2. The present surface, in one sentence, and the log line when it cannot be created.
3. The capture that fills the frame the reader already consumes, and whether the copy is the shared-memory shape.
4. The camera message. Either it is `WebcamMsg`, or the ticket names the new one.
5. On a phone OS, process or library, before a socket path.
6. The ritual: spawn, point or breathe, speak, retire, recorded on that machine before the platform is called available.

Doctor, before any of those binaries exist, will name `linux` `arm64` and `darwin` and will not exec the bundled Linux x86_64 daemon. That naming is PG7 in the plugin epic. It is how the launch can announce this page without offering the wrong ELF.

## The two doors

The plugin calls `presence mcp` when the runtime is installed, and the model asks the person to install `@pachakutech/presence-mcp` when it is missing. The server may start the daemon on the first spawn once that program is present and the gate passes. Piper and Rhubarb stay the person’s.

The browser extension is the other door, for a frontier model that stays in the tab. It is landed on this Linux desktop. Its popup says `Presence is not running` and the extension does not start the daemon. A browser on a Mac or a phone waits on the runtime for that machine. The extension does not grow a phone channel of its own.
