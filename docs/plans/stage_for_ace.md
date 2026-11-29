# Stage for ACE

29 November 2026. Not started. The why and the phase order are [`ace_omni.md`](ace_omni.md). This file is the sequence of tickets. Each one names the functions that already exist, the environment variable that selects the new path, the message that must stay coherent, and the commit that lands it.

The desktop Gaussian stays the body on the layer-shell. Omniverse is a second window that reads a snapshot of the attention the daemon already computed. [`greet_the_jetsons.md`](greet_the_jetsons.md) is a sibling plan. These tickets do not wait on it, and they do not add a JetPack library.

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
- `FaceFrame.jaw_open` is 0 closed and 1 open, scaled by the manifest's `jaw_max_open_deg` when the pose is built. Speech writes it. The current GLB has no viseme morphs, so the live mouth is that jaw.
- `AvatarActor::load` reads one manifest at process start. The path is `PRESENCE_AVATAR_MANIFEST` when that variable is non-empty, otherwise the compiled `assets/avatar_manifest.json` when it exists, otherwise the copy beside the binary. The load parses `asset`, `splatbind`, `jaw_joint`, `jaw_axis`, `jaw_max_open_deg`, and `ground_offset_y`. The GLB owns the skeleton. A failed load leaves the daemon up with no body, unless `PRESENCE_AVATAR_AUTOLOAD` is set. Spawn does not load a second mesh. The GPU expand is built once for that actor.
- `spawnPresence` carries `proposalId`, `presenceId`, `sourceContext`, `styleHint`, and `artifactId`. The MCP tool takes `sourceContext`, `styleHint`, and `artifactId`.
- The daemon binds three sockets, all mode `0600`: `presence.sock`, `command.sock`, `sidecar.sock`. `presence.sock` is JSON proposals. Nothing dense crosses it. `queryScreenText` is a socket kind with no MCP tool.
- ACE Animation Data Format 1.0 is a stream of skeletal poses and audio. `PushAnimationDataStream` carries a header (`SkelAnimationHeader.blend_shapes`, `SkelAnimationHeader.joints`) and then `SkelAnimation` weights, translations, and quaternions. The face weights follow ARKit names, with NVIDIA's own `mouthClose`. The standard rig is a biped whose axes are Y up, X to the avatar's left, Z forward. That axis triple matches `avatar_manifest.json` (`up: +Y`, `left: +X`, `forward: +Z`). The joint names do not match this MakeHuman rig.

## Rules every ticket inherits

1. **The agent contract is unchanged.** No new MCP tool. No new field on `spawnPresence`. No new key on `queryScreenText`. No new `Proposal` variant. A heat grid, a USD file, and an ACE character stay off `presence.sock`.
2. **The Gaussian stays on the layer-shell.** Publishing the stage leaves `AvatarActor`, the expand pass, `DISC_PX`, and `steer` in place. Omniverse is a second view of the same seat and the same aim marks.
3. **The daemon speaks the stage line, and ACE's skeletal stream stays outside it.** `presence-daemon` does not link Kit, Omniverse, Audio2Face, or protobuf. It does not implement `AnimationDataService`. The 181 joint locals stay inside `prepare_skin`.
4. **Selection is environment, then quiet.** An unset or empty `PRESENCE_STAGE` publishes nothing and writes no log line. An unknown value logs once and publishes nothing.
5. **One snapshot, the quantities the desktop already computed.** Heat cells are the stamped `HeatGrid`. Marks are the aim rects `aim_heat_rects` already built. The seat is the point `placement.tick` just returned. The mouth is `jaw_open` and the `talking` flag.
6. **The overlay thread does not wait on a peer.** A full socket or a slow reader drops the line. The present loop, the heat shader, and `MIN_GAP` stay as they are.
7. **A missing peer leaves the desktop alone.** A failed bind logs once. The layer, speech, and highlights keep running.
8. **x86 CI stays free of Kit.** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` needs no Omniverse install. The Python UV map runs under the system Python with no `pxr` import.

## Order

| Ticket | Lands on | Commit title |
| --- | --- | --- |
| AO0 | any machine | `stage: name the situated snapshot` |
| AO1 | any machine | `stage: publish the heat and the aim marks` |
| AO2 | any machine for the script; Kit when the table is filled | `stage: a kit script draws the heat plane` |
| AO3 | the same peer | `stage: the look-at target sits on the aim mark` |
| AO4 | any machine | `avatar: a manifest names its backend` |
| AO5 | the same peer | `stage: an ace usd sits on the same plane` |
| AO6 | waits | none yet |

---

## AO0 — Name the situated snapshot

### Goal

A pure encoder turns the heat grid, the aim marks, the seat, and the mouth into one JSON object. With `PRESENCE_STAGE` unset, nothing in the running daemon calls it. `overlay.rs` is untouched.

### Decisions that bind

1. **The module is `daemon/src/stage.rs`.** `main.rs` declares `mod stage`. The overlay does not call it in this ticket.

2. **`stage_choice(value: Option<&str>) -> StageChoice`.** `None`, `Some("")`, and `Some("0")` are `Off`. `Some("1")` and `Some("json")` are `On`. Any other string is `Off`. The function takes the variable's value, not the process environment.

3. **The line is one JSON object.** `stage_line(&StageSnapshot) -> String` ends with `\n`. Keys are camelCase, in this order:

```json
{
  "magic": "PSTG",
  "version": 1,
  "seq": 1,
  "timeMs": 0,
  "screenW": 1920,
  "screenH": 1080,
  "heat": { "cols": 48, "rows": 27, "cellPx": 40, "values": [0.0] },
  "marks": [
    { "id": "lc-1", "u": 0.1, "v": 0.2, "w": 0.3, "h": 0.04, "x": 192, "y": 216, "pixelW": 576, "pixelH": 43 }
  ],
  "seat": { "x": 560, "y": 360, "edge": 220, "u": 0.349, "v": 0.435 },
  "aim": { "id": "lc-1", "u": 0.1, "v": 0.2, "w": 0.3, "h": 0.04 },
  "talking": false,
  "jawOpen": 0.0,
  "gestureTheta": 0.0,
  "gestureYaw": 0.0,
  "presenceId": "p-abc"
}
```

`magic` is `PSTG`. `version` is `1`. `heat.values` is row-major, length `cols * rows`, cell `(0, 0)` at the top left of the output. `seat.x` and `seat.y` are the disc's top-left in output pixels. `seat.u` and `seat.v` are the disc center: `(x + edge / 2) / screenW`, `(y + edge / 2) / screenH`. `aim` is JSON `null` when no aim box is showing. `presenceId` is JSON `null` when no presence owns the body. `jawOpen` is clamped to `0.0..=1.0`.

4. **`gestureTheta` and `gestureYaw` are the commands `steer` just computed, before the springs.** Theta uses `aim_theta`'s compass (0 below, +π/2 viewer's right). Yaw uses `aim_yaw`'s compass (0 above and below, +π/2 viewer's right). They are `0` when `steer` commands rest, which includes a visible mark while she is quiet. The aim box stays on the line in that case, so a later peer can look at the mark while the local arms stay down.

5. **The encoder checks the grid.** `values.len()` must equal `cols * rows`, both dimensions at least 1, `cellPx` at least 1, and `screenW` and `screenH` at least 1. A failed check returns `Err` and produces no string. Marks are at most 3. A mark with `w <= 0` or `h <= 0` is dropped.

### Acceptance

- **AO0.1** `stage_choice(None)`, `stage_choice(Some(""))`, and `stage_choice(Some("0"))` are `Off`. `stage_choice(Some("1"))` and `stage_choice(Some("json"))` are `On`. `stage_choice(Some("udp"))` is `Off`.
- **AO0.2** A snapshot with `cols` 48, `rows` 27, `cellPx` 40, and 1296 values whose first cell is `1.5` encodes `magic` `PSTG`, `version` `1`, `heat.cols` 48, `heat.rows` 27, `heat.cellPx` 40, and `values[0] == 1.5`.
- **AO0.3** `aim: null` still encodes `gestureTheta` and `gestureYaw`. A value list whose length is not `cols * rows` returns `Err`.
- **AO0.4** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` passes. `overlay.rs` has no `stage::` reference.

### Out of scope

| Left to | What |
| --- | --- |
| AO1 | The socket, the overlay call, the 100 ms send clock. |
| AO2–AO3 | The Kit script and the plane. |
| AO4 | The manifest `backend` key. |
| AO6 | Joint locals, a desktop texture, Audio2Face PCM, `AnimationDataService`. |
| Heat | `CELL_PX`, the weights, `stamp_visible_marks`. |

### Done when

AO0.1–AO0.4 pass. Commit titled `stage: name the situated snapshot`.

---

## AO1 — Publish the heat and the aim marks

### Goal

`PRESENCE_STAGE=1` binds a fourth socket and writes one stage line, at most ten times a second, from the heat grid the overlay already took. Unset, the process binds the same three sockets it binds today.

### Decisions that bind

1. **The socket is a sibling of `presence.sock`.** Path is `PRESENCE_STAGE_SOCKET` when that variable is non-empty, otherwise `socket_path().with_file_name("stage.sock")`. Mode `0600`. Bound only when `stage_choice` is `On`. It is not added to `server.listener_fds()`. A client that writes to it is ignored. The read end stays open so the peer can stay connected, and those bytes are discarded.

2. **One peer.** The accept loop lives on a thread named `stage`. A second connection closes the first. Send is non-blocking. `EAGAIN`, a short write that cannot finish, or a dead peer drops that line. The next line is a full snapshot, never a continuation.

3. **The overlay only hands over the latest snapshot.** After `let (x, y) = placement.tick(...)` in the visible branch of the overlay loop, when `grid` is `Some` and `stage_choice` is `On`, build one `StageSnapshot` and store it in a slot the `stage` thread owns (`Mutex<Option<StageSnapshot>>`). The overlay does not encode JSON and does not call `send`. While `hide` is true, store `None`. A `None` slot sends nothing. The thread encodes with `stage_line` and writes at most one successful line per 100 ms, then takes whatever snapshot has arrived since. `seq` increments once per successful write, starting at 1. `timeMs` is the encode time, unix milliseconds.

4. **Where the fields come from.**

| Field | Source, this frame |
| --- | --- |
| `heat` | the `HeatGrid` just passed to `placement.tick` (`cols`, `rows`, `cell_px`, `heat`) |
| `screenW`, `screenH` | `overlay.output_size()` |
| `seat.x`, `seat.y` | the `(x, y)` `placement.tick` returned |
| `seat.edge` | `overlay.side()` |
| `marks` | the aim boxes. For each id in `server.visible_aim_ids()`, in that order, at most 3: the `UvBox` from `server.visible_interests()`, and the measured pixels from `to_pixels` |
| `aim` | `server.visible_aim` of `avatar.bound_presence`, when both exist |
| `presenceId` | `avatar.bound_presence` |
| `talking`, `jawOpen` | a new `AvatarActor::stage_mouth(&self) -> (bool, f32)` reading `talking` and `face.jaw_open` |
| `gestureTheta`, `gestureYaw` | a new `AvatarActor::stage_gesture(&self) -> (f32, f32)` |

5. **`steer` records the command it just applied.** At the end of `steer`, store `(commanded, yaw_cmd)` on the actor. `stage_gesture` returns that pair. When `demo_motion` is true, `stage_gesture` returns `(0.0, 0.0)` because `tick_avatar` does not call `steer` on that path. `stage_mouth` still reports the live jaw.

6. **Logs.** Unset produces no stage line in the log. `On` logs once: `[stage] publishing <path>`. An unknown `PRESENCE_STAGE` logs once: `[stage] PRESENCE_STAGE=<value>; the stage stays unpublished`. A bind failure logs once: `[stage] bind failed: <error>`. The daemon stays up.

7. **Doctor.** When the choice is `On`, doctor prints one ok line, `stage socket <path>`. It does not connect. When the choice is `Off`, doctor prints nothing about the stage.

### Acceptance

- **AO1.1** With the choice `Off`, a test that runs the overlay's publish helper leaves the slot empty and binds no socket.
- **AO1.2** A loopback test writes one encoded line to a temp `stage.sock`, reads it back, and parses `magic` `PSTG`, `version` 1, and `heat.values` length `cols * rows`. A second snapshot inside the same 100 ms window does not produce a second write.
- **AO1.3** The mark list follows `visible_aim_ids` order, length at most 3. A companion id that is absent from `visible_aim_ids` is absent from `marks`.
- **AO1.4** `cargo test --manifest-path daemon/Cargo.toml --bin presence-daemon` passes. `presence.sock` still accepts `spawnPresence` in the existing socket tests.

### Out of scope

| Left to | What |
| --- | --- |
| AO2–AO3 | Drawing the line. |
| AO4 | Which manifest loaded. |
| AO6 | A configurable rate. The gap is 100 ms in this ticket. |
| The three sockets | Their paths, modes, and tiers. |
| `MIN_GAP`, `CELL_PX`, `DISC_PX` | Untouched. |

### Done when

AO1.1–AO1.4 pass. Commit titled `stage: publish the heat and the aim marks`.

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

3. **Heat.** `/World/Heat` is a texture of size `cols` by `rows` on that plane. Texel `(col, row)` is `values[row * cols + col]`. Row 0 is the top of the plane, the same edge as `v = 0`. The script replaces the texture when `cols` or `rows` change. A line whose `magic` is not `PSTG` or whose `version` is not `1` is skipped, with one log line.

4. **Marks.** `/World/Mark_0`, `/World/Mark_1`, `/World/Mark_2` are quads. Mark `i` uses `marks[i]`. Its corners are `plane_point` of `(u, v)`, `(u + w, v)`, `(u + w, v + h)`, and `(u, v + h)`. A missing entry hides that prim. The quads use the UV box, so they match the measured text rather than the padded paint surface.

5. **The socket.** The script connects to `PRESENCE_STAGE_SOCKET`, otherwise `$XDG_RUNTIME_DIR/pachakutech/stage.sock`. It reads newline-delimited JSON. A decode error skips that line and keeps the previous texture. A refused connection retries every 1 s. The script never opens `presence.sock`.

6. **Prims that AO3 will move already exist.** `/World/LookAtTarget`, `/World/Seat`, and `/World/Presence` are in `stage.usda`. This ticket leaves LookAtTarget and Seat at the plane center. `/World/Presence` carries `presence:talking` (bool, default false) and `presence:jawOpen` (float, default 0). AO2 does not write them yet.

### Acceptance

- **AO2.1** `plane_point(0, 0, 0.5625)` is `(-0.5, 0.28125)`, `plane_point(1, 1, 0.5625)` is `(0.5, -0.28125)`, and `plane_point(0.5, 0.5, 0.5625)` is `(0, 0)`. The test imports `snapshot.py` and does not import `pxr`.
- **AO2.2** `stage.usda` contains the prims `/World/Screen`, `/World/Heat`, `/World/Mark_0`, `/World/Mark_1`, `/World/Mark_2`, `/World/LookAtTarget`, `/World/Seat`, and `/World/Presence`.
- **AO2.3** A synthetic line with `cols` 2, `rows` 2, and `values` `[1, 0, 0, 0]` places `1` at texel `(0, 0)`. The test checks the unpacked array, not a GPU readback.
- **AO2.4** The Kit table below is filled when a Kit session has shown the plane. The commit does not wait on that table.

### Out of scope

| Left to | What |
| --- | --- |
| AO3 | Moving LookAtTarget and Seat, writing the two attributes. |
| AO5 | A character payload. |
| AO6 | A desktop texture on the plane. |
| The daemon | No Rust change in this commit. |

### Done when

AO2.1–AO2.3 pass. Commit titled `stage: a kit script draws the heat plane`. AO2.4 is a filled table.

---

## AO3 — The look-at target sits on the aim mark

### Goal

The same peer moves `/World/LookAtTarget` to the aim box and `/World/Seat` to the disc center, and writes `presence:talking` and `presence:jawOpen`. An ACE Animation Graph authored to track `/World/LookAtTarget` then has a target. This ticket does not author that graph and does not send audio.

### Decisions that bind

1. **Look-at uses the aim box, including while `talking` is false.** When `aim` is an object, `/World/LookAtTarget` translates to `plane_point` of the box center `(u + w / 2, v + h / 2)`. When `aim` is null, LookAtTarget translates to the seat center `plane_point(seat.u, seat.v)`. `gestureTheta` does not place this prim. A quiet highlight still moves it, which is the case where `steer` has commanded theta 0.

2. **The seat prim is the disc center.** `/World/Seat` translates to `plane_point(seat.u, seat.v, aspect_h)` on every applied line. The heat cells under the disc stay whatever the shader left there. The peer does not search the grid for a cold cell. The daemon already chose the seat.

3. **The two attributes update on every applied line.** `presence:talking` is the boolean `talking`. `presence:jawOpen` is the float `jawOpen`. Both live on `/World/Presence`.

4. **`gestureTheta` and `gestureYaw` are stored and not applied to a joint.** The script keeps them on `/World/Presence` as `presence:gestureTheta` and `presence:gestureYaw`. A later graph can read them. This ticket does not rotate a bone by those angles, because they are the local `Point` clip's screen compass, and the ACE rig's joint names are a different skeleton.

### Acceptance

- **AO3.1** Aim `{u: 0, v: 0, w: 1, h: 1}` on a 1920×1080 line places LookAtTarget at `(0, 0)`. A line with `aim: null` and seat center UV `(0.5, 0.5)` places LookAtTarget at the same point.
- **AO3.2** Seat UV `(0, 0)` places `/World/Seat` at `plane_point(0, 0, aspect_h)`.
- **AO3.3** `talking: true` and `jawOpen: 0.4` write `presence:talking` and `presence:jawOpen` to those values. The test uses a stand-in attribute map in `snapshot.py` so Kit can apply the same map onto `pxr` attributes.
- **AO3.4** `gestureTheta` 1.57 does not change LookAtTarget's translation.

### Out of scope

| Left to | What |
| --- | --- |
| AO5 | Referencing a character USD. |
| AO6 | Feeding PCM to Audio2Face. Mapping `gestureTheta` onto a joint. |
| The daemon | No Rust change in this commit. `steer` already recorded the gesture in AO1. |

### Done when

AO3.1–AO3.4 pass under system Python. Commit titled `stage: the look-at target sits on the aim mark`.

---

## AO4 — A manifest names its backend

### Goal

The manifest may say which body it is. The file on disk today, which has no `backend` key, still loads the Gaussian. An ACE bundle is refused by the Gaussian loader, and the desktop manifest is what the layer skins.

### Decisions that bind

1. **`manifest_backend(value: &serde_json::Value) -> Result<Backend, String>` lives next to `AvatarActor::load`.** An absent `backend` is `Legacy`. `"local_gaussian"` is `LocalGaussian`. `"ace_omniverse"` is `Ace`. Any other string is `Err(format!("manifest backend {name}"))`.

2. **`Legacy` is today's load.** `AvatarActor::load` keeps its current checks. A missing `Point` clip still leaves `point_joints` empty. The shipping `assets/avatar_manifest.json` gains no `backend` key in this commit.

3. **`LocalGaussian` adds two clip names.** After a successful load, the rig must contain a clip named `Breathe` and a clip named `Point`. The existing jaw check still applies: a `jaw_joint` that is not on the skin fails the load. The error for the clips is `manifest clips need Breathe and Point`.

4. **`Ace` never becomes the skinned body.** When `PRESENCE_AVATAR_MANIFEST` points at a file whose backend is `Ace`, log once `[avatar] <path> is an ace stage bundle; loading the desktop manifest` and load the compiled `assets/avatar_manifest.json` by the path `avatar_manifest()` would have used with the variable unset. When that compiled file is itself `Ace`, or the load fails, keep the existing no-body path (`spawnPresence` reports `avatar: false`). The ACE file is for the peer in AO5.

5. **Spawn still does not load a mesh.** The choice is the process environment, read once in `avatar_manifest()` before `AvatarActor::load`. A live presence keeps the body the process started with.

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

`PRESENCE_ACE_USD` points the peer at a character the operator exported from ACE. The peer references that file under `/World/Avatar`. The desktop Gaussian is still the layer-shell body. The character's Animation Graph, if the operator authored one, tracks `/World/LookAtTarget` and reads `presence:talking` and `presence:jawOpen`.

### Decisions that bind

1. **The variable belongs to the peer.** `snapshot.py` reads `PRESENCE_ACE_USD`. Unset or empty, `/World/Avatar` has no payload and the markers from AO3 still move. A path that does not exist logs once and leaves `/World/Avatar` empty. The daemon does not read this variable.

2. **The reference is a USD payload.** `/World/Avatar` payloads the file. The peer does not rewrite the character's joints, blend shapes, or Animation Graph. The README states the contract the operator's graph can bind to:

| Prim or attribute | Meaning |
| --- | --- |
| `/World/LookAtTarget` | world translation of the aim-box center on the screen plane |
| `/World/Seat` | world translation of the disc center on that plane |
| `/World/Presence.presence:talking` | the local utterance is playing |
| `/World/Presence.presence:jawOpen` | `FaceFrame.jaw_open`, 0 closed, 1 open |
| `/World/Screen` | the desktop aspect, width 1 |

3. **Audio2Face is not in this path.** Piper keeps the voice. `jawOpen` is the mouth value on the stage. The peer does not open an `AnimationDataService` stream and does not send PCM.

4. **Axes.** The stage plane uses Y up. ACE's standard rig uses Y up, X to the avatar's left, Z forward, which is the same triple as `avatar_manifest.json`. The payload inherits that. This ticket does not add a root rotation to convert a Z-up asset. A Z-up character is fixed in the operator's USD.

### Acceptance

- **AO5.1** With `PRESENCE_ACE_USD` unset, the payload list on `/World/Avatar` is empty, and LookAtTarget still follows AO3.
- **AO5.2** With `PRESENCE_ACE_USD` set to a missing path, the script logs once and the payload list stays empty.
- **AO5.3** With `PRESENCE_ACE_USD` set to an existing file, the payload path is that file. The test uses a temporary `.usda` and checks the payload string. It does not start Kit and does not load NVIDIA libraries.
- **AO5.4** `presence-daemon` contains no reference to `PRESENCE_ACE_USD`. A `rg` over `daemon/` is the check.

### Out of scope

| Left to | What |
| --- | --- |
| AO6 | Audio2Face, joint-local streaming, a desktop texture. |
| The operator's graph | Authoring the look-at inside their ACE character. |
| The Gaussian | It stays on the layer. This ticket does not hide it. |

### Done when

AO5.1–AO5.4 pass. Commit titled `stage: an ace usd sits on the same plane`.

---

## AO6 — Waiting

No commit until a later note names the model and the socket.

Three consumers are the ones the concept leaves open, and each one needs its own ticket when it is started:

- **Joint locals.** `prepare_skin` already holds 181 matrices. Putting them on the stage line would name this MakeHuman rig to ACE. ACE's stream wants the standard biped's joint names. A later ticket picks one of those skeletons and writes a map. Until then the stage line has no `joints` array.
- **Desktop texture.** A downsampled frame is dense. It would travel as its own buffer, on a separate fd, with the stage line carrying only the width and the sequence. It does not become a field of the JSON line.
- **Audio2Face.** ACE's audio header is PCM, mono, 16-bit. The documented example rate is 16000 samples per second. Piper's rate is the model's rate. A later ticket resamples and then speaks `PushAnimationDataStream` from the peer. The daemon's jaw value stays the mouth signal until that exists.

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
| Notes | |
