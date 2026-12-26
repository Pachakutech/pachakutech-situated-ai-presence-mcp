# Presence stage

A Kit peer for the situated snapshot. The daemon publishes `PSTG` and `PSTF` on `stage.sock` when `PRESENCE_STAGE` is `1` or `json`. This directory reads that socket and draws a USD stage. It does not open the presence socket, and `presence-daemon` does not import it.

`npm run build:daemon` does not run this script. The package `files` list does not ship `omniverse/`. Nothing here is installed with pip.

## What the stage holds

`stage.usda` is Y-up. `/World/Screen` is a quad, one unit wide, height `screenH / screenW`, centered on the origin. Local +X is the viewer's right. Local +Y is up. The file's height is `0.5625`, the 1920×1080 fixture.

```text
plane_point(u, v, aspect_h) = (u - 0.5, (0.5 - v) * aspect_h)
aspect_h = screenH / screenW
```

`/World/Heat` is the heat texture on that plane. Texel `(col, row)` is `values[row * cols + col]`. Row 0 is the top edge, the same edge as `v = 0`. The script writes that array in place and allocates a new one only when `cols` or `rows` change.

`/World/Mark_0`, `/World/Mark_1`, and `/World/Mark_2` are quads. Mark `i` uses `marks[i]`. Its corners are `plane_point` of `(u, v)`, `(u + w, v)`, `(u + w, v + h)`, and `(u, v + h)`. A missing entry hides that prim. The quads use the UV box, so they match the measured text rather than the padded paint surface.

`/World/LookAtTarget` springs toward the aim box. The command is `plane_point` of the box center `(u + w / 2, v + h / 2)` when `aim` is an object, and `plane_point(seat.u, seat.v)` when `aim` is null. A quiet highlight still updates that command, while `talking` is false. `gestureTheta` does not place this prim.

`/World/Seat` springs toward `plane_point(seat.u, seat.v, aspect_h)` on every applied `PSTG`. The peer does not search the heat grid for a seat. The daemon already chose it.

Both prims use one critically damped spring, `LOOK_OMEGA` 8, so a step settles in about half a second (`4 / omega`). `apply` integrates with the tick `dt`. A 10 Hz stair does not teleport the prim. A tick longer than a tenth of a second is cut.

`/World/Presence` stores inspectable copies. `presence:jawOpen` is `sample_jaw` on the `PSTF` cues. `t = (time.monotonic_ns() - playheadOriginNs) / 1e9 - latencyNs / 1e9`. That sample matches `FaceAnim::sample`: the cue with the greatest `start <= t`, a fade of `fadeS` (0.06) capped at half that cue's length, and smoothstep `k * k * (3 - 2 * k)` from the previous cue's jaw. The fade lies at the opening of the cue. Jaw is 0 when `t < 0`, when `ended` is true, when the stage has been cleared, and when `t` has reached `max(durationS, the last cue's end)`. `presence:talking` is the fresh `PSTG` boolean, including after the jaw has returned to 0. A hidden snapshot, a snapshot older than `ttlMs`, a disconnect, and `ended: true` store talking false and jaw 0. `presence:gestureTheta` and `presence:gestureYaw` are stored and not applied to a joint.

The heat is the grid from the present fence, published at most ten times a second, so it is already a frame or two behind the marks it was stamped with.

## What the peer writes, and what a graph reads

`/World/Avatar` payloads the file named by `PRESENCE_ACE_USD`. Unset or empty, that prim's payload list stays empty and the markers above still move. A path that is not a file logs once, `[stage] PRESENCE_ACE_USD <path> is not a file`, and the list stays empty. The peer does not rewrite the character's joints, blend shapes, or Animation Graph, and it does not add a root rotation. The stage and the ACE rig are both Y up, with X to the avatar's left and Z forward, the same triple as `avatar_manifest.json`. A Z-up file is fixed by the operator.

`presence-daemon` does not read `PRESENCE_ACE_USD`, `PRESENCE_ACE_SKEL`, `PRESENCE_ACE_VAR_TALKING`, or `PRESENCE_ACE_VAR_JAW`. The Gaussian stays on the layer-shell.

| Peer writes | A graph reads it by |
| --- | --- |
| `/World/LookAtTarget` translation | aiming at that prim. The peer does not write a Vector3 look variable |
| `/World/Seat` translation | the same kind of prim binding, if the operator wants one |
| `/World/Presence.presence:talking` | the inspectable copy. The graph input is `set_variable`, below |
| `/World/Presence.presence:jawOpen` | the jaw from `sample_jaw` on `PSTF`, 0 closed, 1 open |
| `/World/Screen` | the desktop aspect, width 1 |

On the apply tick, after the prims move, a non-empty `PRESENCE_ACE_SKEL` on the Kit stage calls `omni.anim.graph.core.get_character` with that path. A handle and a non-empty `PRESENCE_ACE_VAR_TALKING` calls `set_variable` with the operator's name and the talking bool. A handle and a non-empty `PRESENCE_ACE_VAR_JAW` calls `set_variable` with the sampled jaw. The name is the bare string the operator set. The peer does not prepend `graph:variable:`. Those calls apply in Play. Outside Play the prims still move. A missing handle logs once, `[stage] no animation-graph character at <path>`, and later ticks stay quiet until the path changes or a handle appears.

The jaw float is the cue sample. Piper keeps the voice. This peer does not open an AnimationDataService stream and does not send PCM.

## How a tick runs

A reader thread connects to `PRESENCE_STAGE_SOCKET` when that variable is non-empty. Otherwise it uses `$XDG_RUNTIME_DIR/pachakutech/stage.sock`, or `/tmp/pachakutech/stage.sock` when `XDG_RUNTIME_DIR` is unset. The socket is `SOCK_SEQPACKET`. Each `recv` is one JSON object. The mailbox keeps the newest `PSTG` and the newest `PSTF`. A burst of grids becomes one snapshot. A refused connection retries every second on that thread. `PSTF` is the cue curve for `sample_jaw`. It does not change the texture.

`apply(mailbox)` does no socket I/O. Under Kit it runs once per update, inside one USD change block, and the update event supplies `dt`. The same tick payloads `/World/Avatar` and, when the operator named a SkelRoot, writes the two graph scalars. A missing `dt` does not step the springs. A `hidden` snapshot, a snapshot whose `sampledNs` is older than `ttlMs` against `time.monotonic_ns()`, and a disconnect all clear the texture, hide the three mark quads, return the seat and the look-at prim to the origin, and store jaw 0 and talking false. The subtraction uses `CLOCK_MONOTONIC`, which is what CPython reads on Linux. A datagram whose magic is neither `PSTG` nor `PSTF`, or whose version is not 1, is skipped with one log line. A decode error leaves the previous mailbox entry in place. `PSTF` does not change the heat texture.

## Import an avatar

There is no Kit application in this repository. Kit is the program you install and open this stage in. The import is a file path. Which motions that file's graph performs is [`docs/ace-avatar.md`](../../docs/ace-avatar.md).

`PRESENCE_ACE_USD` is the absolute path of a USD file (`.usd`, `.usda`, or `.usdc`). On each apply the peer sets that path as the only payload of `/World/Avatar`. The mesh stays in the file you named. The peer does not copy it into `stage.usda`, does not retarget joints, and does not turn a Z-up asset onto this stage. This stage and the ACE rig are Y up, X to the avatar's left, Z forward. A Z-up file is corrected before the variable is set.

Unset, empty, or not a file: the payload list stays empty, the plane and the markers still move, and a missing file logs once. The daemon never reads the variable. The Gaussian on the layer shell is unchanged.

NVIDIA's public ACE repository is NIM samples, an Unreal sample, and the Maya and Unreal Audio2Face plugins. It does not ship a USD body. Claire, Mark, and James are Audio2Face face models. The ACE customization guide starts from a template scene opened in USD Composer, which is a longer path than this payload. No open-avatar repository is wired in here.

In the environment that launches Kit:

```text
export PRESENCE_ACE_USD=/absolute/path/to/character.usd
```

Then follow Run, below. Optional, and only in Play: `PRESENCE_ACE_SKEL` is the SkelRoot path, `PRESENCE_ACE_VAR_TALKING` and `PRESENCE_ACE_VAR_JAW` are the bare graph variable names.

On a machine without Kit, the same rule is what `python3 omniverse/presence-stage/test_snapshot.py Ao5Avatar` checks. A path that is a file becomes the payload list. A missing path logs once. An unset variable leaves `/World/Avatar` empty while `LookAtTarget` still moves.

## Run

Open `stage.usda` in Kit, then in the Script Editor:

```python
import sys
sys.path.append("/absolute/path/to/omniverse/presence-stage")
import snapshot
snapshot.install()
```

The Kit table in `docs/plans/stage_for_ace.md` stays empty until a Kit session has shown the plane.

On a machine without Kit:

```text
python3 omniverse/presence-stage/test_snapshot.py
```

Those tests import `snapshot.py` and do not import `pxr`.
