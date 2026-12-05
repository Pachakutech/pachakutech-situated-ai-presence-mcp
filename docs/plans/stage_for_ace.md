# Stage for ACE

29 November 2026. Not started. Revised the same day after [`review_stage_for_ace_and_greet_the_jetsons.md`](review_stage_for_ace_and_greet_the_jetsons.md) Part 1, and again on 4 December 2026 after that review's addendum. The Jetsons half of that review is folded into [`greet_the_jetsons.md`](greet_the_jetsons.md). The why and the phase order are [`ace_omni.md`](ace_omni.md). This file is the sequence of tickets. Each one names the functions that already exist, the environment variable that selects the new path, the message that must stay coherent, and the commit that lands it.

The desktop Gaussian stays the body on the layer-shell. Omniverse is a second window that reads a snapshot of the attention the daemon already computed. [`greet_the_jetsons.md`](greet_the_jetsons.md) is a sibling plan. These tickets do not wait on it, and they do not add a JetPack library.

## From the 29 November review

S1, S2, S3, S5, S6, and S9 are adopted below. S7 already matched AO4, and that ticket is unchanged in substance. S4 and S8 are decided here.

**S4.** The mouth does not get a fast lane. `FaceAnim` is complete when `start_playback` stores `Playing { face, start, child }`. `Speaker::poll` then does `face.sample(elapsed)` with `elapsed = start.elapsed() - cfg.latency`. The cues are the curve. A 10 Hz sample of the live `jaw_open` float, stamped with a playhead, still steps across the 60 ms fade in `FaceAnim::sample` (`FADE_SECONDS`). Timestamps say when to show a sample. They do not invent the samples the fade needed. A 30–60 Hz lane of those floats would stop the aliasing, and it is the wrong encoding of a curve we already hold.

The wire is one `PSTF` datagram per clip: the cue jaws, `CLOCK_MONOTONIC` at `Playing.start`, and `PRESENCE_AUDIO_LATENCY_MS`. The peer runs the same `sample` against `time.monotonic_ns()`. Delivery delay drops out of the mouth. A later sentence replaces the datagram. `clip_finished` (including the early player exit) sends one ended datagram. Seat and aim stay on the 10 Hz `PSTG` snapshot. The peer springs toward them, so those two do not grow a lane either.

**S8.** The plane, the mark quads, and `/World/LookAtTarget` and `/World/Seat` are USD writes. They show with no Animation Graph. Custom attributes on `/World/Presence` are inspectable copies of the same numbers. They are not graph inputs.

Omniverse Animation Graph (`omni.anim.graph.core`, documented as beta) evaluates variables created on that graph, and `get_character` / `set_variable` apply in Play mode. The official example sets the bare name (`"WALKING"`, `"MyBoolean"`). An Isaac Sim 5 report sets `graph:variable:{name}` and, for an IK target, a character-local `Vector3`. This plan does not guess that space. Look-at stays the prim. Talking and jaw are `set_variable` only when the operator names the SkelRoot and the variable names. A missing character handle leaves the plane running and logs once. The Kit table records Play, the handle, and which name string this Kit accepted. A face that moves only through Audio2Face blendshapes waits on AO6. The jaw float is our 0–1 cue sample, not an ARKit weight.

## From the 4 December addendum

R1 and R2 are folded into AO0 and AO3. Neither one changes the wire.

**R1.** `sampledNs` and `playheadOriginNs` are `CLOCK_MONOTONIC` on the daemon's host. The peer subtracts them from `time.monotonic_ns()` in that same time namespace. CPython on Linux takes `time.monotonic_ns()` from `clock_gettime(CLOCK_MONOTONIC)`. `stage.sock` is a filesystem socket, so these tickets have one host. A Kit whose monotonic clock has its own offset is outside the plan, and nothing on the datagram would report the drift. The Kit table records the peer's reading minus `sampledNs` across a few seconds. System-Python tests keep using the language clock.

**R2.** `FaceAnim::sample` returns jaw 0 once `t` reaches `max(duration, the last cue's end)`. The 60 ms fade is the crossfade at the opening of a cue, capped at half that cue's length. It does not hold the last jaw open after the clip. AO1 still retries a `PSTF` that met `EAGAIN`. The peer closes the jaw at that bound with no `ended` datagram. `presence:talking` stays the fresh `PSTG` boolean, so a course can remain marked through the gap before the next clip. A hidden snapshot, a snapshot older than `ttlMs`, a socket disconnect, and `ended: true` store talking false and jaw 0. That is the close when the daemon is gone and the end datagram never arrives.

## Read first

- `docs/plans/ace_omni.md` — the benefits and the phase order
- `docs/architecture.md` — two processes, JSON lines, nothing dense on `presence.sock`
- `docs/plans/complete/control_surface.md` — joint locals, jaw, yaw, and the seat are the body record
- `daemon/src/placement.rs` — `HeatGrid`, `DISC_PX` 220, `placement.tick`
- `daemon/src/screen_heat.rs` — `CELL_PX` 40, `grid_shape`, `stamp_visible_marks`, `W_MARK_HOT` 1.0
- `daemon/src/highlight.rs` — `UvBox`, `to_pixels`, `aim_heat_rects`, `visible` origin top-left, `v` down
- `daemon/src/overlay.rs` — `sync_marks`, `set_heat_marks`, `take_heat_grid`, the loop that calls `placement.tick`
- `daemon/src/avatar/mod.rs` — `AvatarActor::load`, `steer`, `FaceFrame.jaw_open`
- `daemon/src/avatar/aim.rs` — `aim_theta`, `aim_yaw`
- `daemon/src/main.rs` — `avatar_manifest`, `PRESENCE_AVATAR_MANIFEST`
- `assets/avatar_manifest.json` — mesh, splatbind, jaw
- NVIDIA ACE Animation Data Format 1.0 — `AnimationDataService`, `SkelAnimationHeader`, the standard biped, ARKit-style face weights. Archive: `https://archive.docs.nvidia.com/ace/animation-data-format/1.0/index.html`

## What already stands

Do not rebuild any of this, and do not move it to match the sketch in the concept plan.

- Heat is `screen_heat.comp`. The GPU writes one float per cell. After the present fence, `ScreenHeat::collect` copies those floats and `stamp_visible_marks` writes `W_MARK_HOT` (1.0) into a cell whose center lies inside an aim rect, and adds text weight in the 12 px margin. Cells under the disc are left as the shader wrote them. `take_heat_grid` returns that `HeatGrid` and clears it. `grid_shape(1920, 1080)` is 48 columns, 27 rows, cell 40. `MAX_COLS` is 192 and `MAX_ROWS` is 108.
- `placement.tick(grid, dt, idle, screen_w, screen_h)` returns the disc's top-left in output pixels. The overlay writes that point back with `set_bubble_pos` when it changed. The live edge is `overlay.side()` (`DISC_PX` 220 while a presence owns the body, `OBSERVE_PX` 220 while the bubble is idle).
- Marks that enter the heat mask are the aim marks. `overlay.sync_marks` paints every visible box, then returns `aim_heat_rects(&measured, aim_ids)`. `aim_ids` is `server.visible_aim_ids()`. Companion bars stay paint. The heat mask holds three rects. A width of 1 or less is no rect.
- The body's aim box is `visible_aim(presence_id)` while that mark is showing. `steer` runs from `tick_avatar` only when `demo_motion` is false. While `talking` is false, `steer` commands theta 0 and yaw 0. While talking with a mark, the command is `sweep_angle` and `aim_yaw` of that angle. While talking with no mark, the command is `talk_wave` and `talk_yaw`. `root.yaw` follows the yaw spring, which lags the command.
- `aim_theta` is `atan2(dx, dy)` with screen y down: 0 below the figure, +π/2 on the viewer's right, π above, −π/2 on the viewer's left. `aim_yaw` is 0 above and below, +π/2 on the viewer's right, −π/2 on the viewer's left.
- `FaceFrame.jaw_open` is 0 closed and 1 open, scaled by the manifest's `jaw_max_open_deg` when the pose is built. The current GLB has no viseme morphs, so the live mouth is that jaw. The value is a sample of `FaceAnim::sample`, not the source. `FADE_SECONDS` is 0.06. The blend is a smoothstep. `Speaker::poll` runs from the avatar tick (`AVATAR_TICK` is 33 ms) and computes `elapsed` from `Playing.start` minus `SpeechConfig.latency` (`PRESENCE_AUDIO_LATENCY_MS`, default 0). `start_playback` has the whole `FaceAnim` before the player is spawned. `clip_finished` ends the clip when the player has exited early or the face duration has passed.
- `overlay.rs` uses `CAPTURE_INTERVAL` of 100 ms and `AVATAR_TICK` of 33 ms. A present can run on the avatar tick. The heat grid is taken after that present, on the visible branch only.
- `AvatarActor::load` reads one manifest at process start. The path is `PRESENCE_AVATAR_MANIFEST` when that variable is non-empty, otherwise the compiled `assets/avatar_manifest.json` when it exists, otherwise the copy beside the binary. The load parses `asset`, `splatbind`, `jaw_joint`, `jaw_axis`, `jaw_max_open_deg`, and `ground_offset_y`. The GLB owns the skeleton. A failed load leaves the daemon up with no body, unless `PRESENCE_AVATAR_AUTOLOAD` is set. Spawn does not load a second mesh. The GPU expand is built once for that actor.
- `spawnPresence` carries `proposalId`, `presenceId`, `sourceContext`, `styleHint`, and `artifactId`. The MCP tool takes `sourceContext`, `styleHint`, and `artifactId`.
- The daemon binds three sockets, all mode `0600`: `presence.sock`, `command.sock`, `sidecar.sock`. `presence.sock` is JSON proposals. Nothing dense crosses it. `queryScreenText` is a socket kind with no MCP tool.
- ACE Animation Data Format 1.0 is a stream of skeletal poses and audio. `PushAnimationDataStream` carries a header (`SkelAnimationHeader.blend_shapes`, `SkelAnimationHeader.joints`) and then `SkelAnimation` weights, translations, and quaternions. The face weights follow ARKit names, with NVIDIA's own `mouthClose`. The standard rig is a biped whose axes are Y up, X to the avatar's left, Z forward. That axis triple matches `avatar_manifest.json` (`up: +Y`, `left: +X`, `forward: +Z`). The joint names do not match this MakeHuman rig.

## Rules every ticket inherits

1. **The agent contract is unchanged.** No new MCP tool. No new field on `spawnPresence`. No new key on `queryScreenText`. No new `Proposal` variant. A heat grid, a USD file, and an ACE character stay off `presence.sock`.
2. **The Gaussian stays on the layer-shell.** Publishing the stage leaves `AvatarActor`, the expand pass, `DISC_PX`, and `steer` in place. Omniverse is a second view of the same seat and the same aim marks.
3. **The daemon speaks the stage line, and ACE's skeletal stream stays outside it.** `presence-daemon` does not link Kit, Omniverse, Audio2Face, or protobuf. It does not implement `AnimationDataService`. The 181 joint locals stay inside `prepare_skin`.
4. **Selection is environment, then quiet.** An unset or empty `PRESENCE_STAGE` publishes nothing and writes no log line. An unknown value logs once and publishes nothing.
5. **Two datagrams, both latest-wins.** `PSTG` is the heat, the aim marks, the seat, and the aim box, at most ten times a second. `PSTF` is one mouth curve per clip. The live `jaw_open` float is not a third stream.
6. **The overlay thread does not wait on a peer.** A full socket or a slow reader drops the line. The present loop, the heat shader, and `MIN_GAP` stay as they are.
7. **A missing peer leaves the desktop alone.** A failed bind logs once. The layer, speech, and highlights keep running.
8. **x86 CI stays free of Kit.** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` needs no Omniverse install. The Python UV map runs under the system Python with no `pxr` import.
9. **The two timestamps share one clock.** `sampledNs` and `playheadOriginNs` are `CLOCK_MONOTONIC` nanoseconds on the daemon's host. The peer reads `time.monotonic_ns()` in the same time namespace. These tickets do not give `stage.sock` a network address.

## Order

| Ticket | Lands on | Commit title |
| --- | --- | --- |
| AO0 | any machine | `stage: name the situated snapshot` |
| AO1 | any machine | `stage: publish the heat, the aim marks, and the mouth track` |
| AO2 | any machine for the script; Kit when the table is filled | `stage: a kit script draws the heat plane` |
| AO3 | the same peer | `stage: the look-at target sits on the aim mark` |
| AO4 | any machine | `avatar: a manifest names its backend` |
| AO5 | the same peer | `stage: an ace usd sits on the same plane` |
| AO6 | waits | none yet |

---

## AO0 — Name the situated snapshot

### Goal

A pure encoder turns one heat observation into a `PSTG` object and one clip into a `PSTF` object. With `PRESENCE_STAGE` unset, nothing in the running daemon calls either. `overlay.rs` is untouched.

### Decisions that bind

1. **The module is `daemon/src/stage.rs`.** `main.rs` declares `mod stage`. The overlay does not call it in this ticket.

2. **`stage_choice(value: Option<&str>) -> StageChoice`.** `None`, `Some("")`, and `Some("0")` are `Off`. `Some("1")` and `Some("json")` are `On`. Any other string is `Off`. The function takes the variable's value, not the process environment.

3. **`stage_line` encodes one `PSTG` object.** Keys are camelCase, in this order. The bytes are the datagram. There is no length prefix and no reliance on a trailing newline.

```json
{
  "magic": "PSTG",
  "version": 1,
  "seq": 1,
  "frame": 4410,
  "sampledNs": 0,
  "ttlMs": 8000,
  "hidden": false,
  "screenW": 1920,
  "screenH": 1080,
  "heat": { "cols": 48, "rows": 27, "cellPx": 40, "values": [0.0] },
  "marks": [
    { "id": "lc-1", "u": 0.1, "v": 0.2, "w": 0.3, "h": 0.04, "x": 192, "y": 216, "pixelW": 576, "pixelH": 43 }
  ],
  "seat": { "x": 560, "y": 360, "edge": 220, "u": 0.349, "v": 0.435 },
  "aim": { "id": "lc-1", "u": 0.1, "v": 0.2, "w": 0.3, "h": 0.04 },
  "talking": false,
  "gestureTheta": 0.0,
  "gestureYaw": 0.0,
  "presenceId": "p-abc"
}
```

`magic` is `PSTG`. `version` is `1`. `seq` counts successful `PSTG` writes. `frame` increments once per grid the overlay stores. A stored grid whose datagram is dropped leaves a gap. A grid the 100 ms gate skips is not stored and takes no number. `sampledNs` is `CLOCK_MONOTONIC` nanoseconds taken in the overlay immediately after `take_heat_grid` returned that grid. `ttlMs` is 8000, the screen-text `MAX_AGE`. Wall-clock time is not a field. `heat.values` is row-major, length `cols * rows`, cell `(0, 0)` at the top left. Each value is rounded to three decimal places before it is encoded. `seat.x` and `seat.y` are the disc's top-left in output pixels. `seat.u` and `seat.v` are the disc center: `(x + edge / 2) / screenW`, `(y + edge / 2) / screenH`. `aim` is JSON `null` when no aim box is showing. `presenceId` is JSON `null` when no presence owns the body. There is no `jawOpen` on `PSTG`.

A hidden datagram sets `hidden` true, leaves `heat.values` empty, leaves `marks` empty, and leaves `aim` null. `screenW` and `screenH` stay the last output size. The encoder accepts an empty value list only when `hidden` is true.

4. **`face_line` encodes one `PSTF` object.** Same module.

```json
{
  "magic": "PSTF",
  "version": 1,
  "seq": 1,
  "clip": 3,
  "ended": false,
  "playheadOriginNs": 0,
  "latencyNs": 0,
  "durationS": 1.2,
  "fadeS": 0.06,
  "cues": [{ "start": 0.1, "end": 0.4, "jaw": 0.85, "shape": "D" }]
}
```

`clip` increments at each `start_playback`. `playheadOriginNs` is `CLOCK_MONOTONIC` captured in the same breath as `Playing.start = Instant::now()`. `sampledNs` is the same clock, taken in the overlay. The peer subtracts either stamp from `time.monotonic_ns()` only in that same time namespace. `latencyNs` is `SpeechConfig.latency`. `cues` are that clip's `FaceAnim` cues, with `jaw` taken from `shape_target` of the cue's shape letter (A 0.00, B 0.10, C 0.45, D 0.85, E 0.40, F 0.20, G 0.10, H 0.35, anything else 0). An ended datagram sets `ended` true, `cues` to `[]`, and `durationS` to 0. More than 512 cues is `Err`.

5. **`gestureTheta` and `gestureYaw` are the commands `steer` just computed, before the springs.** Theta uses `aim_theta`'s compass (0 below, +π/2 viewer's right). Yaw uses `aim_yaw`'s compass (0 above and below, +π/2 viewer's right). They are `0` when `steer` commands rest, which includes a visible mark while she is quiet. The aim box stays on the line in that case, so a later peer can look at the mark while the local arms stay down.

6. **The encoder checks the grid.** On a visible `PSTG`, `values.len()` equals `cols * rows`, both dimensions are in `1..=192` and `1..=108`, `cellPx` is at least 1, and `screenW` and `screenH` are at least 1. A failed check returns `Err`. Marks are at most 3. A mark with `w <= 0` or `h <= 0` is dropped.

### Acceptance

- **AO0.1** `stage_choice(None)`, `stage_choice(Some(""))`, and `stage_choice(Some("0"))` are `Off`. `stage_choice(Some("1"))` and `stage_choice(Some("json"))` are `On`. `stage_choice(Some("udp"))` is `Off`.
- **AO0.2** A snapshot with `cols` 48, `rows` 27, `cellPx` 40, and 1296 values whose first cell is `1.23456` encodes `magic` `PSTG`, `version` `1`, `ttlMs` 8000, `heat.cols` 48, `heat.rows` 27, `heat.cellPx` 40, and `values[0] == 1.235`. `sampledNs` and `frame` round-trip. A `193×108` grid returns `Err`.
- **AO0.3** `aim: null` still encodes `gestureTheta` and `gestureYaw`. A value list whose length is not `cols * rows` returns `Err`. A hidden datagram encodes `hidden: true` and `heat.values` of length 0.
- **AO0.4** A `PSTF` for cues `(0.1, 0.4, "D")` encodes `jaw` `0.85`, `fadeS` `0.06`, and `playheadOriginNs`. An ended datagram encodes `ended: true` and `cues` `[]`. 513 cues returns `Err`.
- **AO0.5** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` passes. `overlay.rs` has no `stage::` reference.

### Out of scope

| Left to | What |
| --- | --- |
| AO1 | The socket, the overlay call, the 100 ms send clock. |
| AO2–AO3 | The Kit script and the plane. |
| AO4 | The manifest `backend` key. |
| AO6 | Joint locals, a desktop texture, Audio2Face PCM, `AnimationDataService`. |
| Heat | `CELL_PX`, the weights, `stamp_visible_marks`. |

### Done when

AO0.1–AO0.5 pass. Commit titled `stage: name the situated snapshot`.

---

## AO1 — Publish the heat, the aim marks, and the mouth track

### Goal

`PRESENCE_STAGE=1` binds a fourth socket. It writes a `PSTG` datagram at most ten times a second, and a `PSTF` datagram when a clip starts or ends. Unset, the process binds the same three sockets it binds today.

### Decisions that bind

1. **The socket is `SOCK_SEQPACKET`.** Path is `PRESENCE_STAGE_SOCKET` when that variable is non-empty, otherwise `socket_path().with_file_name("stage.sock")`. Mode `0600`. Bound only when `stage_choice` is `On`. It is not added to `server.listener_fds()`. Bytes a client writes are discarded. Each successful `send` is one JSON object. The kernel delivers that object whole or drops it. Sends use `MSG_DONTWAIT | MSG_NOSIGNAL`.

2. **One peer.** The accept loop lives on a thread named `stage`. A second connection closes the first. `EAGAIN` drops that `PSTG` attempt. The next `PSTG` is a later grid, never a tail of the previous datagram. A dead peer closes the fd. The thread stays up and accepts again.

3. **The heat slot is a swap.** `Mutex<Option<StageSnapshot>>`. The overlay assigns `Some(snap)` and releases. The stage thread `take()`s and encodes after the guard is dropped. The overlay does not call `stage_line` and does not call `send`. An atomic `next_due_ns` gates the build: the overlay copies the heat vector only when `CLOCK_MONOTONIC` has reached it and `stage_choice` is `On`. The thread sets `next_due_ns` to 100 ms after a successful `PSTG` write. A grid that arrives while the gate is shut is not stored. No new grid sends nothing. The thread does not repeat the last `PSTG`.

4. **Hide sends one tombstone, then nothing.** On the visible-to-hidden edge the overlay stores a hidden snapshot, ignoring the 100 ms gate. The thread writes that one `PSTG` and then writes no further `PSTG` until a visible grid arrives. A hidden session is distinguishable from a dead daemon for `ttlMs` after that datagram, and distinguishable after that because the peer's own TTL expires.

5. **Where the `PSTG` fields come from.**

| Field | Source, this observation |
| --- | --- |
| `sampledNs` | `CLOCK_MONOTONIC` just after `take_heat_grid` |
| `frame` | increments once per stored grid |
| `heat` | that `HeatGrid` (`cols`, `rows`, `cell_px`, `heat`) |
| `screenW`, `screenH` | `overlay.output_size()` |
| `seat.x`, `seat.y` | the `(x, y)` `placement.tick` returned for that grid |
| `seat.edge` | `overlay.side()` |
| `marks` | for each id in `server.visible_aim_ids()`, in that order, at most 3: the `UvBox` from `server.visible_interests()`, and the measured pixels from `to_pixels` |
| `aim` | `server.visible_aim` of `avatar.bound_presence`, when both exist |
| `presenceId` | `avatar.bound_presence` |
| `talking` | true while `Speaker` has a `Playing` or a course that has started and not finished |
| `gestureTheta`, `gestureYaw` | `AvatarActor::stage_gesture` |

6. **`steer` records the command it just applied.** At the end of `steer`, store `(commanded, yaw_cmd)` on the actor. `stage_gesture` returns that pair. When `demo_motion` is true, `stage_gesture` returns `(0.0, 0.0)`.

7. **The mouth slot is separate, and a dropped `PSTF` is retried.** `start_playback` records `playheadOriginNs` beside `Playing.start`. Once per avatar tick the overlay takes a face event if there is one: a start, or an end from `clip_finished`. It stores that event in a second mutex. The stage thread sends it ahead of any pending `PSTG`, with no 100 ms gate. `EAGAIN` leaves the event in the slot. A newer clip replaces it. On accept, the thread sends the current face event first when one is held. The overlay does not sample `jaw_open` onto this slot.

8. **Logs.** Unset produces no stage line in the log. `On` logs once: `[stage] publishing <path>`. An unknown `PRESENCE_STAGE` logs once: `[stage] PRESENCE_STAGE=<value>; the stage stays unpublished`. A bind failure logs once: `[stage] bind failed: <error>`. The daemon stays up.

9. **Doctor.** When the choice is `On`, doctor prints one ok line, `stage socket <path>`. It does not connect. When the choice is `Off`, doctor prints nothing about the stage.

### Acceptance

- **AO1.1** With the choice `Off`, a test that runs the overlay's publish helper leaves both slots empty and binds no socket.
- **AO1.2** A `SOCK_SEQPACKET` loopback reads one datagram, parses `magic` `PSTG`, `version` 1, and `heat.values` length `cols * rows`. A second grid inside the same 100 ms window produces no second datagram. Encoding runs after the mutex is released: the test holds the observation, and the encoded string is produced from the taken value.
- **AO1.3** The mark list follows `visible_aim_ids` order, length at most 3. A companion id absent from `visible_aim_ids` is absent from `marks`.
- **AO1.4** A reader that never `recv`s, after the send buffer is full, causes `EAGAIN`. The following successful datagram, once the reader drains, parses as one JSON object with `magic` `PSTG` or `PSTF`. The test sends with `MSG_DONTWAIT | MSG_NOSIGNAL`.
- **AO1.5** A clip start produces one `PSTF` whose `playheadOriginNs` is the recorded monotonic time, within the same millisecond as the `Instant` stored on `Playing`. A second start replaces an unsent first. An end produces `ended: true`. No `PSTG` in this test contains `jawOpen`.
- **AO1.6** The hide edge produces one datagram with `hidden: true`, and the next 100 ms of visible-less time produces no further datagram.
- **AO1.7** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` passes. `presence.sock` still accepts `spawnPresence` in the existing socket tests.

### Out of scope

| Left to | What |
| --- | --- |
| AO2–AO3 | Drawing the datagrams. The peer spring. Sampling the cue curve. |
| AO4 | Which manifest loaded. |
| AO6 | A configurable heat rate. The gate is 100 ms in this ticket. Audio2Face PCM. |
| The three sockets | Their paths, modes, and tiers. |
| `MIN_GAP`, `CELL_PX`, `DISC_PX` | Untouched. |

### Done when

AO1.1–AO1.7 pass. Commit titled `stage: publish the heat, the aim marks, and the mouth track`.

---

## AO2 — A Kit script draws the heat plane

### Goal

A Python peer in the repo opens `stage.sock`, reads stage lines, and updates a USD stage: one screen plane, one heat texture, and up to three mark quads. A machine without Kit can still run the coordinate test. The daemon does not import `pxr`.

### Decisions that bind

1. **The peer lives at `omniverse/presence-stage/`.** Files: `stage.usda`, `snapshot.py`, `README.md`. `npm run build:daemon` does not run it. `package.json` `files` does not list `omniverse/`. No pip requirement is added.

2. **The plane.** `/World/Screen` is a quad, width 1, height `screenH / screenW`, centered at the origin. Local +X is the viewer's right. Local +Y is up. The mapping is a pure function in `snapshot.py`:

```text
plane_point(u, v, aspect_h) = (u - 0.5, (0.5 - v) * aspect_h)
aspect_h = screenH / screenW
```

Fixture: `aspect_h` for 1920×1080 is `0.5625`. `(0, 0)` maps to `(-0.5, 0.28125)`. `(1, 1)` maps to `(0.5, -0.28125)`. `(0.5, 0.5)` maps to `(0, 0)`.

3. **Heat.** `/World/Heat` is one texture of size `cols` by `rows` on that plane. Texel `(col, row)` is `values[row * cols + col]`. Row 0 is the top of the plane, the same edge as `v = 0`. The script writes into that texture in place. It allocates a new one when `cols` or `rows` change. A datagram whose `magic` is neither `PSTG` nor `PSTF`, or whose `version` is not `1`, is skipped, with one log line. `PSTF` is stored for AO3 and does not change the texture.

4. **Marks.** `/World/Mark_0`, `/World/Mark_1`, `/World/Mark_2` are quads. Mark `i` uses `marks[i]`. Its corners are `plane_point` of `(u, v)`, `(u + w, v)`, `(u + w, v + h)`, and `(u, v + h)`. A missing entry hides that prim. The quads use the UV box, so they match the measured text rather than the padded paint surface.

5. **The reader is a mailbox.** A reader thread connects to `PRESENCE_STAGE_SOCKET`, otherwise `$XDG_RUNTIME_DIR/pachakutech/stage.sock`, as `SOCK_SEQPACKET`. It `recv`s whole datagrams and keeps only the newest `PSTG` and the newest `PSTF`. Three grids in one tick become one apply. A refused connection retries every 1 s on that thread. `apply(mailbox)` does no socket I/O. The Kit update callback, when Kit is present, calls `apply` once per tick inside one USD change block. The README states that the heat is the grid from the present fence, published at most ten times a second, so it is already a frame or two behind the marks it was stamped with.

6. **Stale and hidden clear the plane.** `apply` of `hidden: true` clears the heat texture, hides the three mark prims, and returns the seat and look-at prims to the plane center. `apply` of a `PSTG` whose `sampledNs` is older than `ttlMs` against `time.monotonic_ns()` does the same clear. The subtraction uses the shared `CLOCK_MONOTONIC` from the rules above. A decode error leaves the previous mailbox entry in place and does not refresh `sampledNs`. Disconnect clears as a tombstone does. AO3 writes jaw 0 and talking false on that same clear. The script never opens `presence.sock`.

7. **Prims that AO3 will move already exist.** `/World/LookAtTarget`, `/World/Seat`, and `/World/Presence` are in `stage.usda`. This ticket leaves LookAtTarget and Seat at the plane center. `/World/Presence` carries `presence:talking` (bool, default false) and `presence:jawOpen` (float, default 0) as inspectable copies. AO2 does not write them yet.

### Acceptance

- **AO2.1** `plane_point(0, 0, 0.5625)` is `(-0.5, 0.28125)`, `plane_point(1, 1, 0.5625)` is `(0.5, -0.28125)`, and `plane_point(0.5, 0.5, 0.5625)` is `(0, 0)`. The test imports `snapshot.py` and does not import `pxr`.
- **AO2.2** `stage.usda` contains the prims `/World/Screen`, `/World/Heat`, `/World/Mark_0`, `/World/Mark_1`, `/World/Mark_2`, `/World/LookAtTarget`, `/World/Seat`, and `/World/Presence`.
- **AO2.3** A synthetic datagram with `cols` 2, `rows` 2, and `values` `[1, 0, 0, 0]` places `1` at texel `(0, 0)`. The test checks the unpacked array, not a GPU readback.
- **AO2.4** The Kit table below is filled when a Kit session has shown the plane. The commit does not wait on that table.
- **AO2.5** A reader fed 100 `PSTG` datagrams in one tick exposes one snapshot to `apply`, and it is the last. `apply` performs no socket call. The test is system Python with no `pxr`.
- **AO2.6** `apply` of `hidden: true`, and `apply` of a `PSTG` older than its `ttlMs`, both clear the texture and hide the mark quads. A datagram with magic `NOPE` leaves the previous snapshot applied.

### Out of scope

| Left to | What |
| --- | --- |
| AO3 | Moving LookAtTarget and Seat, writing the two attributes. |
| AO5 | A character payload. |
| AO6 | A desktop texture on the plane. |
| The daemon | No Rust change in this commit. |

### Done when

AO2.1–AO2.3, AO2.5, and AO2.6 pass. Commit titled `stage: a kit script draws the heat plane`. AO2.4 is a filled table.

---

## AO3 — The look-at target sits on the aim mark

### Goal

The same peer moves `/World/LookAtTarget` toward the aim box and `/World/Seat` toward the disc center, and samples the mouth from `PSTF`. An operator's graph that aims at `/World/LookAtTarget` then has a target. This ticket does not author that graph and does not send audio.

### Decisions that bind

1. **Look-at uses the aim box, including while `talking` is false.** The target point is `plane_point` of the box center `(u + w / 2, v + h / 2)` when `aim` is an object, and `plane_point(seat.u, seat.v)` when `aim` is null. `gestureTheta` does not place this prim. A quiet highlight still updates the target, which is the case where `steer` has commanded theta 0.

2. **The seat target is the disc center.** The commanded point is `plane_point(seat.u, seat.v, aspect_h)` on every applied `PSTG`. The heat cells under the disc stay whatever the shader left there. The peer does not search the grid for a cold cell. The daemon already chose the seat.

3. **Both prims follow through one critically damped spring.** `LOOK_OMEGA` is 8, so a step settles in about half a second (`4 / omega`). `apply` integrates the spring with the tick `dt` and writes the sprung translation. A 10 Hz stair in the datagrams does not teleport the prim. The local arm spring (`AIM_OMEGA` 5/3) stays the arm spring. This constant is for the stage prims.

4. **The jaw is `sample_jaw` on the cue curve.** `t = (time.monotonic_ns() - playheadOriginNs) / 1e9 - latencyNs / 1e9`. The peer uses `time.monotonic_ns()`. On CPython for Linux that reading is `CLOCK_MONOTONIC`, in the same time namespace as the daemon, and the Kit timeline is not the playhead. `sample_jaw` matches `FaceAnim::sample`: the cue with the greatest `start <= t`, a fade of `fadeS` (0.06) capped at half that cue's length, and smoothstep `k * k * (3 - 2 * k)` from the previous cue's jaw to this cue's jaw. The fade lies at the opening of the cue. Jaw is 0 when `t < 0`, when `ended` is true, when the snapshot is hidden or the stage has been cleared, and when `t` has reached `max(durationS, the last cue's end)`. That bound closes the clip. An absent `ended` datagram still closes the jaw there. `/World/Presence.presence:jawOpen` stores the sample. `/World/Presence.presence:talking` stores the `PSTG` boolean while that snapshot is fresh, including after this clip's jaw has returned to 0. A hidden snapshot, a snapshot older than its `ttlMs`, a socket disconnect, and `ended: true` store talking false and jaw 0. These attributes are the inspectable copy. AO5 is what speaks to an Animation Graph.

5. **`gestureTheta` and `gestureYaw` are stored and not applied to a joint.** The script keeps them on `/World/Presence` as `presence:gestureTheta` and `presence:gestureYaw`. This ticket does not rotate a bone by those angles, because they are the local `Point` clip's screen compass, and the ACE rig's joint names are a different skeleton.

### Acceptance

- **AO3.1** After the spring has settled, aim `{u: 0, v: 0, w: 1, h: 1}` on a 1920×1080 datagram places LookAtTarget at `(0, 0)`. Aim null and seat center UV `(0.5, 0.5)` settle at the same point. One apply at `dt` 1/60 from the origin moves the prim strictly less than the full step.
- **AO3.2** Seat UV `(0, 0)` is the spring target `plane_point(0, 0, aspect_h)`. The settled prim is that point.
- **AO3.3** Cues `(0.0, 0.1, jaw 0)` then `(0.1, 0.5, jaw 0.85)` with `fadeS` 0.06 yield jaw 0 at `t = 0.1`, jaw 0.425 at `t = 0.13`, and jaw 0.85 at `t = 0.16`. `ended: true` yields 0. A `PSTF` with `durationS` 0.5, one cue `(0.0, 0.5, jaw 0.85)`, and no `ended` datagram yields jaw 0 at `t = 0.5`. The same cue with `durationS` 0.4 yields jaw 0.85 at `t = 0.45` and jaw 0 at `t = 0.5`. `presence:jawOpen` stores the sample. `talking: true` on a fresh `PSTG` stores `presence:talking` even when the jaw sample is already 0. The test uses a stand-in attribute map so Kit can copy the same map onto `pxr` attributes.
- **AO3.4** `gestureTheta` 1.57 does not change the look-at spring target. A `PSTG` with no accompanying `PSTF` leaves the jaw at 0.
- **AO3.5** After a fresh `PSTG` with `talking: true` and a `PSTF` whose `durationS` is 1.0, a disconnect leaves `presence:jawOpen` at 0 and `presence:talking` false. An apply of a `PSTG` whose `sampledNs` is older than `ttlMs` does the same. Neither case applies an `ended` datagram.

### Out of scope

| Left to | What |
| --- | --- |
| AO5 | Referencing a character USD. |
| AO6 | Feeding PCM to Audio2Face. Mapping `gestureTheta` onto a joint. |
| AO5 | `set_variable` on a character handle. |
| The daemon | No Rust change in this commit. The cue track and the gesture command were recorded in AO1. |

### Done when

AO3.1–AO3.5 pass under system Python. Commit titled `stage: the look-at target sits on the aim mark`.

---

## AO4 — A manifest names its backend

### Goal

The manifest may say which body it is. The file on disk today, which has no `backend` key, still loads the Gaussian. An ACE bundle is refused by the Gaussian loader, and the desktop manifest is what the layer skins.

### Decisions that bind

1. **`manifest_backend(value: &serde_json::Value) -> Result<Backend, String>` lives next to `AvatarActor::load`.** An absent `backend` is `Legacy`. `"local_gaussian"` is `LocalGaussian`. `"ace_omniverse"` is `Ace`. Any other string is `Err(format!("manifest backend {name}"))`.

2. **`Legacy` is today's load.** `AvatarActor::load` keeps its current checks. A missing `Point` clip still leaves `point_joints` empty. The shipping `assets/avatar_manifest.json` gains no `backend` key in this commit.

3. **`LocalGaussian` adds two clip names.** After a successful load, the rig must contain a clip named `Breathe` and a clip named `Point`. The existing jaw check still applies: a `jaw_joint` that is not on the skin fails the load. The error for the clips is `manifest clips need Breathe and Point`.

4. **`Ace` never becomes the skinned body.** When `PRESENCE_AVATAR_MANIFEST` points at a file whose backend is `Ace`, log once `[avatar] <path> is an ace stage bundle; loading the desktop manifest` and load the compiled `assets/avatar_manifest.json` by the path `avatar_manifest()` would have used with the variable unset. When that compiled file is itself `Ace`, or the load fails, keep the existing no-body path (`spawnPresence` reports `avatar: false`). The ACE file is for the peer in AO5.

5. **Spawn still does not load a mesh.** The choice is the process environment, read once in `avatar_manifest()` before `AvatarActor::load`. A live presence keeps the body the process started with. The 29 November review's S7 is this boundary: the clip-name check applies to a manifest that opts into `local_gaussian`, and today's file has no `backend` key.

### Acceptance

- **AO4.1** A JSON object with no `backend` key is `Legacy`. `{"backend": "local_gaussian"}` is `LocalGaussian`. `{"backend": "ace_omniverse"}` is `Ace`. `{"backend": "custom"}` is an error.
- **AO4.2** `Legacy` on `assets/avatar_manifest.json` still loads, and the log line still reports the splat count, the joint count, and the jaw name.
- **AO4.3** `LocalGaussian` on a manifest whose GLB has no clip named `Point` fails with `manifest clips need Breathe and Point`. The shipping asset is not that fixture. The fixture can be a parsed clip-name list passed to the checker, so the test does not need a second GLB.
- **AO4.4** `spawnPresence`'s fields in `protocol.rs` are unchanged. `src/index.ts` registers no new tool.

### Out of scope

| Left to | What |
| --- | --- |
| AO5 | The peer opening the ACE USD. |
| AO6 | A guest retarget onto these 181 joints. A second glass weight. Reloading the GLB after spawn. |
| MCP | `setAvatar`, `listAvailableAvatars`, `retireAvatar`, and an `avatarBundle` argument. The selector is `PRESENCE_AVATAR_MANIFEST`, which already exists. |

### Done when

AO4.1–AO4.4 pass. Commit titled `avatar: a manifest names its backend`.

---

## AO5 — An ACE USD sits on the same plane

### Goal

`PRESENCE_ACE_USD` points the peer at a character the operator exported. The peer references that file under `/World/Avatar`. The desktop Gaussian is still the layer-shell body. The plane from AO3 keeps moving when the payload has no graph. A graph moves when the operator names it and Kit is in Play.

### Decisions that bind

1. **The USD path belongs to the peer.** `snapshot.py` reads `PRESENCE_ACE_USD`. Unset or empty, `/World/Avatar` has no payload and the markers from AO3 still move. A path that does not exist logs once and leaves `/World/Avatar` empty. The daemon does not read this variable.

2. **The reference is a USD payload.** `/World/Avatar` payloads the file. The peer does not rewrite the character's joints, blend shapes, or Animation Graph. The README splits the contract into what the peer writes and what a graph has to be authored to read:

| Peer writes | A graph reads it by |
| --- | --- |
| `/World/LookAtTarget` translation | aiming at that prim. The peer does not write a Vector3 look variable |
| `/World/Seat` translation | the same kind of prim binding, if the operator wants one |
| `/World/Presence.presence:talking` | the inspectable copy. The graph input is `set_variable`, below |
| `/World/Presence.presence:jawOpen` | the jaw from `sample_jaw` on `PSTF`, 0 closed, 1 open |
| `/World/Screen` | the desktop aspect, width 1 |

3. **`set_variable` is a second write, and only for two scalars.** On the apply tick, after the prims move, the peer tries `omni.anim.graph.core.get_character(PRESENCE_ACE_SKEL)` when that variable is non-empty and the `pxr` apply path is live. A handle, and a non-empty `PRESENCE_ACE_VAR_TALKING`, calls `set_variable` with that name and the bool. A handle, and a non-empty `PRESENCE_ACE_VAR_JAW`, calls `set_variable` with the sampled jaw. The name string is whatever the operator set. This ticket tries the bare name. It does not prepend `graph:variable:`. The system-Python test uses a stand-in with `set_variable(name, value)` and never imports `omni.anim.graph`.

4. **A missing handle leaves the plane running.** One log: `[stage] no animation-graph character at <path>`. The following applies do not repeat it until the path changes or a later apply finds a handle. `get_character` and `set_variable` are documented to apply in Play mode. Outside Play the prims still move, and the log is the record that the graph did not.

5. **Audio2Face is not in this path.** Piper keeps the voice. The jaw float is the cue sample. The peer does not open an `AnimationDataService` stream and does not send PCM. ARKit blendshapes, including NVIDIA's `mouthClose`, are AO6.

6. **Axes.** The stage plane uses Y up. ACE's standard rig uses Y up, X to the avatar's left, Z forward, which is the same triple as `avatar_manifest.json`. The payload inherits that. This ticket does not add a root rotation to convert a Z-up asset. A Z-up character is fixed in the operator's USD.

### Acceptance

- **AO5.1** With `PRESENCE_ACE_USD` unset, the payload list on `/World/Avatar` is empty, and LookAtTarget still follows AO3.
- **AO5.2** With `PRESENCE_ACE_USD` set to a missing path, the script logs once and the payload list stays empty.
- **AO5.3** With `PRESENCE_ACE_USD` set to an existing file, the payload path is that file. The test uses a temporary `.usda` and checks the payload string. It does not start Kit and does not load NVIDIA libraries.
- **AO5.4** With `PRESENCE_ACE_SKEL`, `PRESENCE_ACE_VAR_TALKING`, and `PRESENCE_ACE_VAR_JAW` set, a stand-in character receives `set_variable` for those two names and no other names. With the skel path empty, `set_variable` is not called and the prim translations still update. A stand-in that returns no character logs once across two applies.
- **AO5.5** `presence-daemon` contains no reference to `PRESENCE_ACE_USD`, `PRESENCE_ACE_SKEL`, `PRESENCE_ACE_VAR_TALKING`, or `PRESENCE_ACE_VAR_JAW`. A search over `daemon/` is the check.

### Out of scope

| Left to | What |
| --- | --- |
| AO6 | Audio2Face, joint-local streaming, a desktop texture. |
| The operator's graph | Authoring the look-at inside their ACE character. |
| The Gaussian | It stays on the layer. This ticket does not hide it. |

### Done when

AO5.1–AO5.5 pass. Commit titled `stage: an ace usd sits on the same plane`.

---

## AO6 — Waiting

No commit until a later note names the model and the socket.

Three consumers are the ones the concept leaves open, and each one needs its own ticket when it is started:

- **Joint locals.** `prepare_skin` already holds 181 matrices. Putting them on the stage line would name this MakeHuman rig to ACE. ACE's stream wants the standard biped's joint names. A later ticket picks one of those skeletons and writes a map. Until then the stage line has no `joints` array.
- **Desktop texture.** A downsampled frame is dense. It would travel as its own buffer, on a separate fd, with the stage line carrying only the width and the sequence. It does not become a field of the JSON line.
- **Audio2Face.** ACE's audio header is PCM, mono, 16-bit. The documented example rate is 16000 samples per second. Piper's rate is the model's rate. A later ticket resamples and then speaks `PushAnimationDataStream` from the peer, with ARKit-style weights and NVIDIA's `mouthClose`. Until then the mouth on the stage is the `PSTF` jaw sample.

`AnimationDataService` stays out of `presence-daemon` across that later work as well. The peer is the client.

---

## Kit table

Filled when someone runs AO2 in Kit. Empty cells stay empty until then.

| | |
| --- | --- |
| Date | |
| Kit version | |
| `stage.sock` path | |
| First applied `seq` | |
| Heat `cols` × `rows` | |
| A mark quad on the plane | |
| LookAtTarget moved with a highlight | |
| Seat moved with the disc | |
| `PRESENCE_ACE_USD` loaded, if tried | |
| Kit in Play when the graph was tried | |
| `get_character` path and whether it returned a handle | |
| `set_variable` name that this Kit accepted, bare or `graph:variable:` | |
| Jaw moved from a `PSTF` clip | |
| Peer monotonic minus `sampledNs`, a few seconds apart | |
| Notes | |
