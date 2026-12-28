# Pachakutech Presence

Both local and cloud agents may use this library to obtain a presence
situated at the user interface. Each MCP client is given or may provide
an avatar on the user's compositor, and is provided with a typed contract
for reading & marking that screen, speaking through the avatar,
walking the user through a tour of a provided knowledge base and observing
the user's response.

In this package is the MCP binding, the `presence` CLI, and a Linux x86_64
daemon leveraging Vulkan and Wayland (with ARM support in our near-term plans).
The account of what that daemon actually does is [`docs/situated-presence.md`](docs/situated-presence.md).
The processes and the sockets are [`docs/architecture.md`](docs/architecture.md).
How an agent, person or browser starts a kb tour is [`docs/start_the_tour.md`](docs/start_the_tour.md).
The overarching vision is [`docs/vision.md`](docs/vision.md).
How an ACE character is chosen, and which motions its graph performs, is [`docs/ace-avatar.md`](docs/ace-avatar.md).
The notes under `docs/plans/` are future and completed plans.

![Situated presence](docs/assets/nomind.jpg)

## An asynchronous "blackboard" of event-synchronized multi-rate GPU channels backed by thin messages

Each GPU actor posts a frame-coherent, immutable message on its own channel
when its work finishes, replacing the previous one; readers--other
channels or the renderer--take the latest complete message:

The split is the G-buffer idea, applied to compute state. A G-buffer
keeps albedo, normal, and depth for one frame. Here, a channel keeps the
data columns of one pass, and the channels keep their own clocks: the words
on the glass, the heat cells, the pose &c:

| Channel                  | Typical Rate                                                      | Primary Producer                                                       | Primary Consumer(s)                                                                           | Coherence Unit                                           | 
|--------------------------|-------------------------------------------------------------------|------------------------------------------------------------------------|-----------------------------------------------------------------------------------------------|----------------------------------------------------------|
| OCR / Screen-Text        | ~2.5 s                                                            | Tesseract worker                                                       | Locate, tours                                                                                 | One full capture                                         |
| UI Heatmap               | ~10 Hz                                                            | Capture + placement                                                    | Seat selection. `PSTG` on `stage.sock` when `PRESENCE_STAGE` is on                            | Heat grid + stamps                                       | 
| Avatar Pose              | 30 Hz                                                             | Pose tick / control surface                                            | Expansion. The stage carries the gesture angles and the mouth clip, not the 181 matrices     | Pose record                                              |
| Presence Expansion       | 30 Hz                                                             | avatar_expand.comp                                                     | Projection                                                                                    | Finished splat cloud                                     |
| Gaussian Splatting       | Present rate                                                      | Projection + raster                                                    | Compositor / output                                                                           | Projected discs                                          |
| Camera Ego Pose          | TBD (planned)                                                     | Tracking / webcam                                                      | Aim, 3D projection, stage                                                                     | Pose + intrinsics                                        |
| **Supporting Channels**  |                                                                   |                                                                        |                                                                                               |                                                          |
| Screen Capture / Ingress | ~10 Hz. A dma-buf stays on the GPU when the device can import one | Compositor screencopy (`zwlr_screencopy`, optional dma-buf import)     | Heatmap, appearance sampling, OCR worker. Jetson and an Omniverse texture are planned        | One full frame                                                                           |
| Webcam Ingress           | Camera native rate (often 15–30 Hz)                               | V4L2 / dma-buf webcam path                                             | Face-region appearance, future ego-pose / attention, Jetson vision or face pipelines          | One camera frame + timestamp                             |
| Voice / Speech Bundle    | Asynchronous (posts on completion; typically seconds)             | Piper + Rhubarb pipeline (out-of-process)                              | Pose tick (jaw), audio playback, and `PSTF` on the stage. Audio2Face is a later ticket        | Complete utterance bundle (audio + cues + face track)    |
| Mark / Highlight State   | Event-driven (on highlight / locate / tour commands) + fade timer | Highlight / locate / tour logic                                        | Heatmap (hot stamps), gesture aim, tint layer, and up to three aim marks on `PSTG`           | Set of active rectangles + remaining duration + aim flag |

Writers do not wait on one another. Each one leaves a finished buffer,
and the next reader takes the latest complete copy. For the body, that
reader is the expand pass. One dispatch binds this tick's skin matrices
and morph weights, with the mesh beside them, and writes one finished
splat per sample. Locate reads the screen-text channel. Placement reads
the heat, including the marks that channel has stamped hot. The voice
posts when the line is ready, and the pose tick polls that message.


## Applications of the Situated Presence Runtime:
![So ya got a home-made brain](docs/assets/homemade_brain.jpg)
**"So ya got a home-made brain?"** -Cindy, _Space Truckers_

There are 3 ways which LLMs interface with the Situated Presence Runtime:

Detailed features of the situated runtime can be queried and driven by a cloud or local LLM through the [*MCP Commands](#mcp-commands).
Applications of the runtime can be formed by placing a model(s) in the sidecar harness.
Models can be added to the high-frequency, time-rectified Perception -> Presence daemon alongside other Perception Actors.

### Sidecar Applications
We supply a second, harness for a "sidecar" LLM which allows users to package models they
supply in an application that uses our user interfaces through the MCP Commands;
our research assistant is an example of such an application.

### A research tour

![Tour Animation](docs/assets/mortal-wasteland480.gif)

There are three ways to start a deterministic tour once the loci are stored:

- **A frontier model** in the conversation calls `showCitations`. You
  confirm with `presence tour-start <projectId>` and leave
  `presence tour-drive <projectId> --presence <id>` running.
- **Citations you write yourself** are the same commands, via
  `presence show-citations <file>`. No model is required. A local path
  in that file is refused.
- **The browser popup** sends the tabs you check, and an assertion when
  you type one. That path needs the daemon and `presence sidecar listen`
  with `PRESENCE_LFM3_ENDPOINT` and `PRESENCE_LFM3_MODEL` pointed at a
  local completion server. `presence bridge-install` registers the
  native host. The popup stores the project and asks the sidecar to
  compile. The driver walks loci that are already stored. The citations
  file is the start that stores them.
  
[`docs/start_the_tour.md`](docs/start_the_tour.md) details the procedure further.

`presence sidecar '{"op":"map", ...}'` writes a model object you already
formed onto `sidecar.sock`. It does not call the completion server. A
`draftProject` of public URLs is stored as a draft, and a draft waits
for `confirmProject` on `command.sock` before its pages are fetched.
The CLI does not wrap that confirm. The walk that opens the window is
`show-citations`, then `tour-start`, then `tour-drive`.

### Browser tab summarization:


### MCP Commands

The daemon copies its environment at start. The shell that runs
`presence daemon start` has to export `PRESENCE_PIPER_MODEL`,
`PRESENCE_RHUBARB_BIN`, `WAYLAND_DISPLAY`, and `XDG_RUNTIME_DIR`. Rhubarb's
`res/` directory sits beside the rhubarb binary. A variable exported
after start does not reach the process, and `speak` still returns
success. `PRESENCE_LFM3_ENDPOINT` and `PRESENCE_LFM3_MODEL` are read by
the sidecar process, not by the daemon. `DISPLAY` is the shell that
runs `tour-drive`, because that process opens the browser.

```bash
presence daemon start
id=$(presence spawn)                 # stdout is only the id
presence highlight "$id" 0.53 0.46 0.12 0.12 45
presence speak "$id" "The sentence inside the mark."
presence retire "$id"
```

General search is supported across web and local repositories. If the phrase is found within the range, it is tinted with the words spoken.

```bash
presence highlight-and-speak "$id" --source web --query "fellow-mortal" \
  --text "The sentence inside the mark."
presence highlight-query "$id" --source pdf --uri ./notes.pdf --page 2 \
  --query "the clause in question"
```

`highlight-and-speak` defaults the tint to 90 seconds. Pass `--seconds`
to override. The ceiling is 360. A reply that walks through more than
one passage is annotated once. `text` is the spoken reply. `--cues` is
a JSON list of `{at, query}` beside it. `at` names one sentence of that
reply. `query` is the passage to find on the page, a phrase or
`start ... end`. The runtime splits the reply, binds each cue to a
sentence, and finds the first passage before any audio. Later passages
move with the sentence clips. On the web the open tab's find brings the
phrase into view. The browser's highlight is cleared before the
photograph. One photograph is the box. A miss is tried again after the
page has had 1.5 seconds to settle. A second miss stands. The tint uses
that box. A phrase the find does not see stops the search. A PDF is
searched in its text layer, and Evince turns to that page. `--page` wins
when the call names one. Evince's search highlight stays off. A terminal,
an editor, and a document window are one read of the glass already up.
The document reader does not send keys. The tint comes down while the
page moves, and the new box goes up when the crop passes. A miss leaves
the tint down. The voice continues. The tint stays for the passage and
drops when that passage ends. The safety cap is about as long as the
words. The binding rules are in
[Annotating the reply](docs/situated-presence.md#annotating-the-reply).
`highlight-query` is the same find and tint with no speech. Stdout is one JSON object: the locate box,
`highlight.status`, and, when it speaks, `speak.status`. `--source` is
`web`, `pdf`, `terminal`, `doc`, or `ide`. On the web the browser's find
moves the page. PDF takes a path, and the text layer names the page.
Terminal, doc, and ide read a window already up and do not type into it.
`ide` is the editor window (`code`, `code-oss`, `cursor`, `zed`,
`jetbrains`); reveal the line first.

A terminal, a PDF, a document, and the editor read the daemon's latest
screen-text message before the screenshot. The message is the columns
of one capture (`text`, `x`, `y`, `w`, `h`, `conf`), kept for about
eight seconds after it is posted. One hit in the chosen window is the
measure, and the method is `screen-text-memory`. The crop is still read
before a tint. A quiet message, two hits, or a failed crop uses the
screenshot path. The web measure is the photograph after the browser's
find, because that find has just moved the page. `presence screen-text`
prints the message. It does not tint and it does not speak.

`u`, `v`, `w`, and `h` are fractions of the whole composited output,
origin at the top left, `v` downward. A bare `highlight` lasts 5 seconds
unless a duration is passed. The daemon clamps a duration to between 1
and 360. The arms move only while audio is playing and the tint is
still up. After the tint fades, the presence keeps the rectangle and
the stored rectangle does not hold the pose. `speak` returns when the
line is accepted. A second `speak` replaces the line still playing. A
daemon restart drops every live id. `highlight-and-speak` and
`highlight-query` are the fused path. `locate` still returns the box
alone.

The same proposals exist as MCP tools. The binding registers the full
list in [`src/index.ts`](src/index.ts). A locate failure inside either
fused tool does not tint and does not speak. The project tools are how
a tour is asked for. The hands on the glass are the person's: yellow is
skip, green is accept, red is deny.

Expected motion, the corner rule, and the camera are written out in
[`docs/situated-presence.md`](docs/situated-presence.md). A one-page
printing of the contract is
[`docs/contract-onepager.html`](docs/contract-onepager.html).

| Tool                         | Pattern   | Does                                                                                                                                                                                                                                                                                                                                      |
|------------------------------|-----------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `manifestHighlight`          | ephemeral | Tints a full-screen UV box. The tint fades. The box remains until replace or retire                                                                                                                                                                                                                                                       |
| `locateScreenRegion`         | read      | Finds a phrase and returns UV JSON. A single hit in the screen-text memory can supply the words. It does not mark or speak                                                                                                                                                                                                                |
| `highlightAndSpeak`          | fused     | Speaks `text`. One passage passes `query`. Several passages pass `cues`, each naming a sentence of `text` and the words to find on the page. The first passage is tinted before any audio. Later ones move with the sentence clips and hold the tint for the utterance. One gate tick. A miss on the first passage does not tint or speak |
| `manifestHighlightFromQuery` | fused     | Finds the phrase and tints it. No speech                                                                                                                                                                                                                                                                                                  |
| `spawnPresence`              | instanced | Returns a `presenceId`. The first live presence receives the body                                                                                                                                                                                                                                                                         |
| `animatePresence`            | instanced | Speaks `text` through that presence                                                                                                                                                                                                                                                                                                       |
| `retirePresence`             | instanced | Ends it and frees the slot                                                                                                                                                                                                                                                                                                                |
| `addArtifact`                | instanced | Holds a local `.splat` or `.ply`. The file is read by the daemon. The cloud is not the avatar                                                                                                                                                                                                                                             |
| `retireArtifact`             | instanced | Drops a held cloud                                                                                                                                                                                                                                                                                                                        |
| `showCitations`              | project   | Creates the project from quotes, waits for the map, selects loci, and leaves the tour at `awaitingStart`                                                                                                                                                                                                                                  |
| `createProject`              | project   | Opens a project of public URLs. A path is refused                                                                                                                                                                                                                                                                                         |
| `queryProject`               | project   | Reads sources, loci, and the register: skip, accept, deny                                                                                                                                                                                                                                                                                 |
| `startProjectTour`           | project   | Asks the daemon to start. The reply waits for the person's confirm                                                                                                                                                                                                                                                                        |
| `addSources`                 | project   | Adds public URLs                                                                                                                                                                                                                                                                                                                          |
| `exportProject`              | project   | Writes the bibliography files the daemon returns                                                                                                                                                                                                                                                                                          |
| `listPhraseFlags`            | read      | Reads the session ledger. It is empty after a daemon restart. The project remains                                                                                                                                                                                                                                                         |
| `createPresenceTask`         | task      | Opens a session task. The client does not automatically write user decision data                                                                                                                                                                                                                                                          |
| `queryPresenceTask`          | task      | Reads that task                                                                                                                                                                                                                                                                                                                           |
| `cancelPresenceTask`         | task      | Dismisses task.                                                                                                                                                                                                                                                                                                                           |

The screen-text worker reads the whole output as a page
(`tesseract --psm 3 tsv`). A tour keeps the words inside the latched
viewer. `presence screen-text` prints the latest message.

The MCP process applies a policy gate before the socket: 1.5 seconds
between calls to the same tool, at most three presences, at most twenty
artifacts. Retire is not rate-limited. A presence started from the CLI
does not pass through that gate. The CLI and the MCP server write the
same socket.


## Building from this repository

Rust and Cargo are required only for a daemon built here. Shader compile
needs `glslangValidator` (`glslang` on Arch). Run time needs
`vulkan-icd-loader` and a vendor driver.

```bash
git clone https://github.com/Pachakutech/pachakutech-situated-ai-presence-mcp.git
cd pachakutech-situated-ai-presence-mcp
npm install
npm run prepare:package   # tsc, cargo build --release, stage into native/linux-x64
npm link
```

`presence daemon start` runs `native/linux-x64/presence-daemon`. A binary
left in `daemon/target` is not that file. `scripts/stage-daemon.mjs`
copies the release build into place. On darwin that copy is
`native/darwin-arm64` or `native/darwin-x64`. `presence daemon start`
there stays refused until the ritual in
[`docs/plans/presence_on_mac.md`](docs/plans/presence_on_mac.md) is
written into `src/macRitual.ts`. The contributor recipe, including
the speech variables, is [`docs/dev/debug_build.txt`](docs/dev/debug_build.txt).
The overlay and the ingress path are summarized in
[`daemon/README.md`](daemon/README.md).

`prepare:package` assembles the tarball. `npm publish` runs it from
`prepublishOnly`. `npm install` does not.

## Install — Linux x86_64

```bash
npm install -g @pachakutech/presence-mcp
presence doctor
presence daemon start
presence setup claude
```

The package contains the Node binding, the CLI, a prebuilt
`presence-daemon`, and `skills/presence/SKILL.md`. Install does not
compile anything and does not start the daemon. `presence setup claude`
runs `claude mcp add presence -- presence mcp` and copies the skill to
`~/.claude/skills/presence`. `setup codex` and `setup grok` do the same
for those clients. The agent then launches `presence mcp` on stdio. That
process talks to `$XDG_RUNTIME_DIR/pachakutech/presence.sock`.

The daemon runs in a logged-in desktop session, as that user, never as
root. Stop it with `presence daemon stop`. `presence daemon path` prints
the binary that `start` will launch. Its stdout and stderr go to
`$XDG_RUNTIME_DIR/pachakutech/presence-daemon.log`.

The host session is not in the package:

- Linux x86_64.
- A Wayland session (`WAYLAND_DISPLAY`). Hyprland is the compositor this
  was built against.
- A Vulkan loader and a vendor driver.
- The DRM render node (`/dev/dri/renderD128`). logind grants this to the
  seat. Membership of the `render` group is the fallback.
- `/dev/video*` when the webcam is wanted. On most distributions that is
  the `video` group. A missing webcam permission fails quietly.

On a machine with no Vulkan driver the daemon prints the error and exits.
On a working desktop it names the GPU, reports whether dma-buf import is
available, runs a one-splat smoke dispatch, and only then listens. A
failed smoke dispatch is fatal.

If the daemon is down, the binding falls back to `notify-send` and
appends to `~/.local/state/pachakutech-presence/log.jsonl`.

There is no auto-update.

```bash
npm outdated -g --depth=0
npm update -g @pachakutech/presence-mcp
presence daemon restart
presence --version
presence daemon status
```

On Omarchy, [`docs/omarchy.md`](docs/omarchy.md) records an
`omarchy-mise-install` line that has not been verified. The npm install
above is the one that matches this tree.

### Neighboring components

The Mac check in [`docs/plans/presence_on_mac.md`](docs/plans/presence_on_mac.md)
is a check of that machine. Spawn, a point or a breath, a speak, and a
retire, written down with the machine and the arch. Grok is one caller.
Claude and Codex are the others. The roadmap uses the same four steps
for any platform it calls available.

**An agent, on Linux or on a Mac.** Grok, Claude Code, and Codex each install as an ordinary
program on both systems. The conversation stays on the
machine.

`npm install` of this package is refused on a Mac today. The published
binary is Linux x86_64. The agent CLIs come from their own vendors.
Once `presence` is on `PATH`:

```bash
presence setup grok
presence setup claude
presence setup codex
```

Each line registers the server with that CLI and copies the skill into
its skills directory.
On a Mac the registration can succeed while `presence daemon start`
still refuses. The tools are there. The body waits on the check above,
and on a darwin binary in this package.

**A voice.** On Linux user supplies Piper and Rhubarb. The shell that runs
`presence daemon start` exports `PRESENCE_PIPER_MODEL` and
`PRESENCE_RHUBARB_BIN` before the process starts. The package does not
download them. The Mac build simply speaks with the system voice!

**A small model for the sidecar.** Optional. Normal LLM MCP calls need no
sidecar model, and neither does a citation review if a frontier model is present.
weights. The browser popup application does. The sidecar is a second
process which calls an OpenAI-compatible server. This design
was written around Liquid's LFM3-1.7B, a 4-bit GGUF of about a
gigabyte:
[LiquidAI/LFM3-1.7B-GGUF](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF).
The QAD Q4_0 file on that page is the one they train to survive 4-bit.
llama.cpp needs a build that knows LFM3; their card says b11960
(v0.8.0) or newer. Any other GGUF that server can load is a fine
substitute. The package does not fetch weights.

```bash
llama-server -m LFM3-1.7B-QAD-Q4_0.gguf -ngl 0 --port 8080
```

`-ngl 0` keeps the model off the GPU on this Linux desk, where the disc
and the model would share the Iris Xe. On a Mac, Metal is a fine place
for the same file. It is still a separate process from the daemon.

```bash
export PRESENCE_LFM3_ENDPOINT=http://127.0.0.1:8080
export PRESENCE_LFM3_MODEL=<an id that GET /v1/models lists>
presence sidecar listen
```

Ollama, or any server with those `/v1` routes, is the same two
variables. A trailing `/v1` on the endpoint is accepted. `presence
doctor` says whether the endpoint answers and whether the id is in the
list. The daemon does not read the variables. With the endpoint unset,
`sidecar listen` prints `sidecar: endpoint unset` and returns.


## Manifesting and marking

### How the default avatar is drawn

The pose row of the blackboard is the control surface. It is the small
record the daemon computes so the GPU can draw the avatar, and, when the stage
is on, the snapshot a second body reads. Every 33 ms, while
she is on screen, that record holds five things:

- **Breath.** Where she is in the idle clip.
- **Gesture.** Which frame of the `Point` clip her arms are on, taken
  from the live highlight.
- **Jaw.** How open the mouth is, taken from the speech cues.
- **Yaw.** How far she has turned toward the mark.
- **Seat.** Where the disc is sitting, chosen from the heat field.

`speak` and `highlight` are the commands a client sends. The daemon
turns them into this record. The client does not send joints.

The expand pass (`avatar_expand.comp`) reads the pose as 181 skin
matrices, one 4×4 per joint, and rebuilds about
50,000 Gaussians on the posed mesh. The default avatar body has 181 joints, which determine splat positions during the expand.

Speech on this machine is currently handled by Piper and Rhubarb. Audio
is generated from supplied text, with sentences processed asynchronously
and in parallel but with concatenated playback and the jaw following the
spoken audio. While the avatar is speaking, it will gesture towards an
area of the screen--usually the highlighted text--by selecting a frame
of `Point` which correlates to screen angle. Frames 1–140 animate her
left hand--for items of interest on the viewer's right and 220-360 is her right
hand (140-220 are two-handed motions). The camera rotates one half-turn
about X--a quarter turn toward either side--as that `Point` is advanced
towards 90 and 270. With no mark while speaking, the right arm goes out
to frame 20 and back, and the body yaws about two degrees.

![Presence Animation](docs/assets/trim-hollow.gif)

A discussion regarding the byte layout of that pose — the 181 matrices,
the push constant, the 96-byte splat — and of the stage lines that
carry the same attention without those matrices, is in [`docs/control-surface.md`](docs/control-surface.md).
The corner rule and the camera are discussed in
[`docs/situated-presence.md`](docs/situated-presence.md). Shader history
is [`docs/gpu-splat-pipeline.md`](docs/gpu-splat-pipeline.md).

### Ingress

Ingress is collected and shared within the blackboard as a co-equal perception actor.

### This desktop

Screen capture is `zwlr_screencopy_manager_v1` on the Wayland session
this daemon was built against, which is Hyprland. About ten times a
second the compositor names a frame. When the GPU can import a dma-buf,
that frame stays on the device. Otherwise the same screencopy lands in
one reused shared-memory buffer. The startup log names the GPU, says
whether dma-buf import is available, and then says whether the capture
thread is on the dma-buf path or the shared-memory path.

The webcam is V4L2, YUYV, three buffers exported as dma-bufs. The steady
path does not map those buffers for a CPU read. A full mailbox hands
the buffer back to the camera. The present thread retires a buffer
after the frame that used it.

Body colour is sampled from the screen capture and, for the face, from
the webcam. `PRESENCE_APPEARANCE_BAKE=1`, `true`, or `yes` draws the
joint palette instead. The variable is read once, when the process
starts.

The screen-text worker takes its own shared-memory copy of the whole
output and runs Tesseract in page mode (`--psm 3`). A crop of a box
stays on block mode. The disc is painted flat grey in that copy, so the
body is not indexed. The message is the OCR row: columns `text`, `x`,
`y`, `w`, `h`, `conf`, offered for about eight seconds.

### NVIDIA, and the boards that share a GPU

The Jetson notes treat the same channels as the place a JetPack peer
would write. An Argus peer would fill the webcam slot the V4L2 camera
uses now. A small TensorRT library would post the same screen-text
columns. A VPI rescale would prepare a frame for that reader. The
published package is still Linux x86_64. An arm64 daemon staged beside
it is the packaging step, and it waits on a board. The concept is
[`docs/plans/meet_the_jetsons.md`](docs/plans/meet_the_jetsons.md). The
tickets are [`docs/plans/greet_the_jetsons.md`](docs/plans/greet_the_jetsons.md).

Omniverse is a reader, not a second capture. `PRESENCE_STAGE=1` or
`json` binds `stage.sock` and publishes the heat grid, up to three aim
marks, the seat, the aim box, and the mouth clip. The peer is
`omniverse/presence-stage/snapshot.py`. The Gaussian on the layer shell
stays the desktop body. The 181 joint matrices stay in the expand pass.
Audio2Face, and a map onto an ACE skeleton, are later tickets. How
the character file is chosen, and which motions that file's graph
performs, is [`docs/ace-avatar.md`](docs/ace-avatar.md). The
concept is [`docs/plans/ace_omni.md`](docs/plans/ace_omni.md). The
tickets are [`docs/plans/stage_for_ace.md`](docs/plans/stage_for_ace.md).
The lines are in [`docs/control-surface.md`](docs/control-surface.md).

### Other platforms

GNOME and KDE speak different capture and overlay protocols. A portal
capture and another overlay would be a new ticket. Nothing in the tree
binds them.

A phone does not grow this daemon. The desktop bridge is native
messaging between a browser extension and a host on this machine. That
channel is not the one a phone has. Where a presence can stand, which
platforms are available, and the Mac-first order of the ports, is
[`docs/plugin-roadmap.md`](docs/plugin-roadmap.md).

## Where the process sits

The MCP server is a child of the agent CLI, on stdio, on this machine.
It inherits the desktop session, including `WAYLAND_DISPLAY`,
`XDG_RUNTIME_DIR`, and `DBUS_SESSION_BUS_ADDRESS`. A systemd unit would
have to be given that environment on purpose. This process does not.
The sidecar and `tour-drive` are further processes in that same session.
The daemon is the one that owns the GPU.

The binding knows the schema. The daemon knows the device. They exchange
one JSON object per line and no buffers. That boundary is described in
[`docs/architecture.md`](docs/architecture.md).

MIT licensed.
[github.com/Pachakutech/pachakutech-situated-ai-presence-mcp](https://github.com/Pachakutech/pachakutech-situated-ai-presence-mcp).
