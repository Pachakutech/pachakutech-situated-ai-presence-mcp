# Architecture

The behaviour of the figure, the highlight, and speech is
[`situated-presence.md`](situated-presence.md). How a person starts a tour
is [`start_the_tour.md`](start_the_tour.md). This file is the processes
and the sockets between them.

## Why the GPU sits in its own process

MCP's TypeScript SDK runs on Node. A `VkDevice`, a dma-buf import, and the
layer shell live more naturally in a long-running process. The split is:

- **MCP binding** (`src/`, TypeScript). The typed front door. Owns the
  tool schema and the policy gate. Speaks MCP over stdio to the agent CLI
  that launched it. Knows nothing about Vulkan. Connects to the daemon
  over `presence.sock` (`src/daemonClient.ts`) and falls back to the
  notify-send stub when nothing is listening.
- **Presence daemon** (`daemon/`, Rust). Owns the GPU, the layer-shell
  surfaces, the actor registry, speech, and the project store. Knows
  nothing about MCP. Screen and webcam ingress are ticked. The daemon
  does not spawn Chromium or Evince, and it does not open a CDP client.
- **Sidecar** (`src/sidecar/`, TypeScript). The local completion client.
  One job, then exit, or `sidecar listen` for the browser's compile
  line. It writes `sidecar.sock`. It does not hold the body.
- **Bridge** (`src/bridge/`). The native-messaging host the browser
  launches. It stores checked tabs on `presence.sock` and asks the
  sidecar to compile. The daemon does not read that browser stream.
- **Tour driver** (`tour-drive`). A Node process you can stop on its own.
  It opens the parked page, reads the glass, tints, and speaks. Stopping
  it brings the marks down.

```
 agent CLI (Claude Code, Codex, Grok, ...)
        │  MCP over stdio
        ▼
 MCP binding (Node) ── policy gate, typed tools ──
        │  presence.sock   JSON lines, several clients
        ▼
 Presence daemon (Rust) ── Vulkan, layer shell, registry, body, projects ──
        │
        ├── command.sock     the person's confirm, notes, docmap, ledger
        ├── sidecar.sock     drafts from the local model
        ├── stage.sock       heat, marks, seat, aim, mouth clip, when the stage is on
        ▼
 GPU: screencopy of the output, webcam, avatar expand,
      depth-tested discs on a layer-shell surface

 llama-server  ← HTTP ←  sidecar listen (sidecar-jobs.sock)
                              ▲
 browser extension ── native messaging ── bridge host
```

They talk in JSON lines. Nothing dense — no buffers, no pixels — crosses
a socket. The screen-text worker is inside the daemon. Its message is
columns of words, not the frame.

## The proposal line

Request, binding to daemon:

```json
{ "kind": "highlightRegion", "proposalId": "a1b2", "presenceId": "p-xyz", "description": "the red error banner", "u": 0.1, "v": 0.2, "w": 0.3, "h": 0.15, "durationSeconds": 5 }
```

Response:

```json
{ "proposalId": "a1b2", "status": "ok", "detail": { "regionId": "r-a1b2", "resolvedBounds": [0.1, 0.2, 0.3, 0.15], "durationSeconds": 5 } }
```

On failure:

```json
{ "proposalId": "a1b2", "status": "error", "error": "no live presence with id p-xyz" }
```

Each tool in `src/index.ts` has a matching `Proposal` variant in
`daemon/src/protocol.rs`, kept in lockstep by hand. `queryScreenText` is
the other direction: a socket kind with no MCP tool. It returns the
latest screen-text message. The binding registers nineteen tools. The
body tools are spawn, speak, highlight, locate, and the fused
find-and-speak pair. The project tools are `createProject`,
`queryProject`, `addSources`, `startProjectTour`, `showCitations`, and
`exportProject`. The task tools and `listPhraseFlags` read the session
the daemon holds.

## Sockets and tiers

The daemon binds three mode `0600` Unix sockets under
`$XDG_RUNTIME_DIR/pachakutech/` unless an override is set. A fourth,
`stage.sock`, is bound only when `PRESENCE_STAGE` is `1` or `json`.

| Socket | Env | Tier | Who writes it |
|---|---|---|---|
| `presence.sock` | `PRESENCE_DAEMON_SOCKET` | T2 | MCP binding, CLI body commands, the bridge |
| `command.sock` | `PRESENCE_COMMAND_SOCKET` | T1 | `tour-start`, `ask`, `note`, `docmap`, `ledger` |
| `sidecar.sock` | `PRESENCE_SIDECAR_SOCKET` | T3 | `presence sidecar` jobs |
| `stage.sock` | `PRESENCE_STAGE_SOCKET` | — | The daemon, `PSTG` and `PSTF` datagrams. The peer's bytes are discarded |

`sidecar-jobs.sock` (`PRESENCE_SIDECAR_JOBS`) is bound by
`sidecar listen`, not by the daemon. The bridge writes one compile line
there and reads one reply.

Tier belongs to the listener that accepted the connection. A message
body cannot name one. T0 is physical input on the overlay and has no
socket. The kinds that predate the ledger are allowed only on T2. T1
and T3 answer those kinds with `not_allowed_for_tier:<kind>`.

`createTask`, `cancelTask`, `queryTask`, `resolveItem`, and `tourSignal`
are allowed on T1 and T2. `draftTask` is allowed only on T3.
`selectLoci` and `startProjectTour` are allowed on T1 and T2, and
refused on T3. `confirmProject` is T1. A tour move is not a socket kind.
The daemon permits `WebFind`, `PdfPage`, or an 80px `Nudge`, and the
locator performs it. The tour driver does not photograph the window, and
the web placement it uses leaves the nudge at zero.

`buildDocMap` is allowed on T1 and T2. `queryDocMap` and `readPassages`
are allowed on T1, T2, and T3. `queryDocMap` is the scored search.
`readPassages` returns the file in order, from `since`, at most 20, and
does not score. The map is an index of a file. It does not move a page.

`observePhrase` is allowed only on T3. `listPhraseFlags` and
`subscribeLedger` are allowed on T1, T2, and T3.

If `command.sock` or `sidecar.sock` cannot be bound, the daemon logs the
error and keeps the sockets that did bind. `presence.sock` failing is
still fatal. The Node policy gate does not decide tier. It rate-limits
MCP tool calls: 1.5 seconds between calls to the same tool, at most
three live presences, at most twenty held artifacts, and no rate limit
on retire. The CLI writes the same proposals and does not pass through
that gate. The daemon has one body. The first live presence is given it.

## Projects, hands, and the ledger

The ledger is in memory. It is empty when the daemon starts and is not
kept across a restart. An acknowledgement or a decision is written only
from physical input, tier T0. The hands are skip, accept, and deny.
Yellow, green, and red are those three. The client LLM's context is not
this list. When that context is compacted, the client reads
`listPhraseFlags` again.

The project store is files under `$PRESENCE_PROJECTS_DIR` (default
`$XDG_DATA_HOME/pachakutech/projects`, else
`~/.local/share/pachakutech/projects`): `project.json`, `loci.jsonl`,
`tasks.jsonl`, `events.jsonl`, and an empty `export/`. A ledger event
that names a project is appended there before the call returns. The
session ledger is still empty after a restart. The project remains. The
store is not a scroll guide, and the locator does not read it.

T2 may create a project of public `http` and `https` URLs. A path, a
directory, `grantedRoots`, and `allowPrivateNetwork` from T2 are
`schema`. T1 may submit a file or a directory snapshot, and
`grantedRoots` names the directories that snapshot may enter. T3 may
draft a project of public URLs. That project is stored with `draft:
true`. A draft is not queued for mapping. `confirmProject` on
`command.sock` runs the checks and clears the draft. The CLI does not
wrap that confirm. `showCitations` creates an active project on T2, so
its pages map without that extra step.

`showCitations` waits for the map, selects loci for ask `ak-1`, and
calls `startProjectTour`. The reply is `awaitingStart`. `tour-start`
sends the confirm on `command.sock`. `tour-drive` is the process that
opens the window. The daemon records the open request. The driver
launches the browser.

## Ingress

Screen and webcam are ticked. Capture pauses when the session is hidden:
lock, screensaver, or sleep.

- **Screen.** `zwlr_screencopy_manager_v1` captures the output.
  `zwp_linux_dmabuf_v1` is the GPU path: the compositor names a dma-buf
  and Vulkan imports it when `VK_KHR_external_memory_fd`,
  `VK_EXT_external_memory_dma_buf`, and
  `VK_EXT_image_drm_format_modifier` are present. Otherwise the same
  screencopy lands in one reused `wl_shm` memfd. The startup line that
  says dma-buf import `yes` or `no` is the import probe. The capture
  line says `dmabuf` or `SHM`. Hyprland dropped `wlr_export_dmabuf`.
  This daemon does not bind it.
- **Webcam.** V4L2, YUYV, three buffers exported as dma-bufs. The steady
  path does not map those buffers for a CPU read. A full mailbox returns
  the buffer to the camera. The present thread retires a buffer after
  the frame that used it.
- **Screen text.** A worker beside that loop takes one reused
  shared-memory screencopy when it is free, runs `tesseract --psm 3 tsv`
  on the whole frame, and posts one message: the columns `text`, `x`,
  `y`, `w`, `h`, and `conf`, every word from that single capture. A crop
  of a box stays on page-segmentation mode 6. A clean frame can skip
  Tesseract when `PRESENCE_SCREEN_REGIONS=1`; crops of dirty rectangles
  use `--psm 6`, and the default is the whole-frame `--psm 3` pass. The
  present thread does
  not wait, and it does not read the imported dma-buf. The message is
  offered for eight seconds after it is posted. The disc is painted flat
  grey in the copy, so the body is not indexed. The book is cleared when
  the session is hidden. Locate reads the latest complete message and
  keeps the words in the chosen window. A tour keeps the words whose
  centers sit inside the latched viewer. The record of the message is
  [`plans/complete/screen_text_memory.md`](plans/complete/screen_text_memory.md).
  The page mode is [`plans/complete/page_for_the_frame.md`](plans/complete/page_for_the_frame.md).

## Compute pipeline

`daemon/src/pipeline.rs` allocates the dynamic splat SSBO, the 64-slot
bone palette, the projected-output SSBO, and the eviction list. SPIR-V
for `splat_projection.comp` and `splat_eviction.comp` is compiled at
build time and embedded. Startup runs a one-splat smoke tick and refuses
to serve if the dispatch fails. The pipeline then stays up for the life
of the process.

The avatar does not travel through that 64-slot palette.
`avatar_expand.comp` skins the 181-joint proxy and writes finished
Gaussians. The projection pass consumes those positions. The raster is a
depth-tested disc on the layer-shell surface. The pose that crosses the
bus, and the buffers that stay on the device, are
[`control-surface.md`](control-surface.md).

## The overlay

A `wlr-layer-shell-unstable-v1` surface, `exclusive_zone = -1`, empty
input region on the disc. Pointer and keyboard fall through the figure.
The surface is 220 pixels on a side, idle and with a presence. A second
layer carries the highlight tint, under the figure. The tour's arrows
and the note field are further layers. The highlight accepts the hand.

The disc moves. `placement.rs` reads a heat grid built from the screen
capture and seeks a cold seat. A visible aim mark is stamped hot so the
body does not sit on the sentence it is indicating. Companion bars on
the same page are paint. They do not take the point, and they do not
enter the heat.

## What speech and a mark become

`animatePresence` takes `text`. The client does not author joints, blend
shapes, or a pose code. Piper synthesizes. Rhubarb reads the wave. The
jaw follows the cue curve. The arms, while audio is playing, sample the
`Point` clip at the screen angle of the live highlight. `Breathe` keeps
the spine. With no mark, the arms go out to frame 20 and back. The
expand pass on the device rebuilds the cloud from that pose. A learned
map from the sentence to a pose code is not in the tree.

`addArtifact` holds a local `.splat` or `.ply`. The daemon reads the
file. The cloud is not the avatar, and `Point` does not skin it.

## What is still open

- A learned map from `animatePresence`'s text to a pose code. The running
  body samples `Breathe` and `Point`.
- A description that is not the words on the glass, such as "the red
  banner". The daemon receives `u`, `v`, `w`, and `h` for that box. A
  phrase of visible text is measured by locate.
- Viseme morph targets on the current GLB. The jaw moves. The shape keys
  do not, because they are not in the file.
- A microphone ingress actor. Speech playback is not that actor.
- Storing the spans a sidecar compile proposes, so a browser capture
  becomes the loci a tour walks. The host holds those spans today.
  `showCitations` is the start that stores loci and leaves
  `awaitingStart`.
- A CLI wrapper for `confirmProject`, and for a directory submitted on
  `command.sock`.
- Moving the presence and artifact caps out of the per-session policy
  gate and into the daemon, so two MCP processes share one budget. The
  socket already accepts more than one client. The body is still one
  body.

`wlr-screencopy` and `wlr-layer-shell` are wlroots protocols. Hyprland
implements them on its own, and this daemon was built against that
session. A GNOME or KDE session would need a portal capture and a
different overlay. That port is not in the tree.
