# The control surface

The control surface is the pose channel of the blackboard. It is the
small record the daemon computes so the GPU can draw the figure. A
client sends `speak` and `highlight`. The daemon turns those into this
record. The client does not send joints.

Every 33 ms, while she is on screen, the record holds five things:

- **Breath.** Where she is in the idle clip, a 60-second loop.
- **Gesture.** Which frame of `Point` her arms are on. A visible
  highlight picks the angle. With speech and no mark, the arms go out
  to frame 20 and back.
- **Jaw.** How open the mouth is, from the speech cues, or from a
  manual debug weight. This export has no viseme morphs, so the weight
  array is empty and the jaw is one extra rotation.
- **Yaw.** How far she has turned toward the mark, at most a quarter
  turn. The turn follows the angle she was commanded, and it settles
  in about 2400 milliseconds.
- **Seat.** The layer origin, two integers, chosen from the heat grid.
  The disc is 220 pixels on a side.

What leaves the CPU for the layer-shell body is that pose already
multiplied out. One hundred
and eighty-one skin matrices, one 4×4 per joint, plus a morph weight.
`avatar_expand.comp` rebuilds every Gaussian on its deformed triangle
and stores a finished splat. The projection shader draws those splats.
It already knew how to draw a finished cloud. An ordinary cloud is
rigid, or bound into a palette of 64 bones. This skeleton has 181
joints, and each sample belongs to a triangle of the MakeHuman proxy,
so the expand is the step that meets the projector halfway.

The hands on a tour are a different surface. Yellow is skip, green is
accept, red is deny. Those clicks are physical input. The sockets are
[`architecture.md`](architecture.md). The three starts are
[`start_the_tour.md`](start_the_tour.md). The rest of this note is the
byte layout of the pose, for someone reading the shader or the log.

The numbers below are this export: 181 joints, 14,517 vertices, 26,756
triangles, 50,000 samples.

## The pose

`tick_avatar` builds the pose while the figure is visible and the layer
is the 220-pixel disc. The clock is 33 ms.

1. Socket commands are applied: bind, speak, rest, a manual jaw.
2. The clock advances.
3. `steer` aims two springs from the mark that is still tinted. With a
   mark, the arm command is an angle in the `Point` clip and the yaw
   command is `aim_yaw` of that angle, at most a quarter turn. With
   speech and no mark, the arms go to frame 20 and back and the yaw
   peaks at two degrees. Otherwise both commands are 0. The springs are
   critically damped at 5/3 rad/s, a settle of about 2400 milliseconds.
   She holds the middle of a highlight for five seconds, then travels
   the corner arc over 15.
4. `skeleton_pose` samples `Breathe` across a 60-second period and
   copies ten arm joints from `Point` at the aim time: both segments of
   each upper arm, both segments of each lower arm, and both wrists.
   The spine stays on the breath.
5. The jaw, when the speech track or a manual weight has opened it, is
   one extra local rotation on the jaw joint. The axis and the 25°
   limit come from the manifest. This export has no morph targets. The
   weight array is empty, and the slot for it remains.
6. One root matrix sits above every parentless joint. Its rotation is
   yaw about Y. `FACING_YAW` is 0, so the camera's half-turn is not in
   this matrix. Its translation Y is reduced by `ground_offset_y`. On
   this export that value is −0.028, and the subtraction lifts the
   soles onto y = 0.

`Rig::skin_matrices_into` walks the joints parent-first. A joint's
world matrix is its parent's world times its local translation and
rotation. A root joint uses the root matrix in place of a parent. The
skin matrix is that world matrix times the joint's inverse bind. Both
are column-major `mat4`, sixteen floats, translation in the last
column. The pose quaternions on the CPU are glTF order `(x, y, z, w)`.
The matrices are what leave the CPU.

The seat is the layer origin, two integers, chosen from the heat grid.
The camera that frames the body is a projection uniform: a dual
quaternion `Rx(π)`, and a focal length of `1.55` times the layer edge.
The look height is the upper chest of the seated figure. The disc
center is that height, and the aim reads from the disc center. Both
are applied when the finished splats are drawn.

## What a stage reads

`PRESENCE_STAGE=1` or `json` publishes the same attention on
`stage.sock`, without the 181 matrices. Unset or empty, the socket is
not bound and the daemon writes no stage line. The path is
`PRESENCE_STAGE_SOCKET`, or `stage.sock` beside `presence.sock`. It is
`SOCK_SEQPACKET`, mode `0600`. A datagram is one JSON object. Bytes a
peer writes are discarded. `presence doctor` prints the path and does
not connect. The sockets as a set are
[`architecture.md`](architecture.md).

`PSTG` is one heat observation, at most ten times a second. The gate is
100 ms. The line carries `sampledNs` (`CLOCK_MONOTONIC` on this host),
`ttlMs` 8000, the screen size, the heat grid (`cols`, `rows`,
`cellPx`, `values`), up to three aim marks, the seat (`x`, `y`,
`edge`, and `u`, `v` across the screen), the aim box, `talking`,
`gestureTheta`, `gestureYaw`, and `presenceId`. A hidden snapshot
keeps the screen size and sends an empty grid, an empty mark list, and
a null aim. The heat is the grid from the present fence, so it is
already a frame or two behind the marks stamped into it.

`PSTF` is one mouth clip, written when a clip starts and when it ends.
It carries `playheadOriginNs` on the same clock, `latencyNs`,
`durationS`, `fadeS` 0.06, and the cues. Jaw on a cue is the 0–1
weight of that cue's shape letter, the weight the desktop mouth
already uses. An ended clip has no cues and a duration of 0. The fade
blends the opening of a cue. It does not hold the jaw open past the
clip.

`gestureTheta` and `gestureYaw` are the `Point` clip's screen compass.
They are stored. They are not a bone rotation for an ACE rig. That
compass belongs to this MakeHuman skeleton, and the ACE biped's joint
names are a different list. The 181 skin matrices stay in
`prepare_skin` and on the expand path above.

The peer is `omniverse/presence-stage/snapshot.py`. Importing a
character is `PRESENCE_ACE_USD` set to a USD file. Kit is the program
that opens the stage. Which motions that file's graph performs is
[`ace-avatar.md`](ace-avatar.md). The peer keeps the newest
`PSTG` and the newest `PSTF` and moves a screen plane, the heat
texture, up to three mark quads, `/World/LookAtTarget`, and
`/World/Seat`. `PRESENCE_ACE_USD` payloads `/World/Avatar`. The daemon
does not read that variable. Talking and jaw are written to an
Animation Graph only when the operator names the SkelRoot and the two
variable names. With no graph, the plane and the markers still move.
The Gaussian on the layer shell remains the desktop body. A map of
these joints onto the ACE biped, and Audio2Face, are later tickets.
The record of the tickets is
[`plans/stage_for_ace.md`](plans/stage_for_ace.md).

## What crosses on each tick

`AvatarExpand::record` host-writes two buffers and a 40-byte push
constant, then dispatches.

| Bytes | Contents |
|---|---|
| 11,584 | 181 skin matrices, `mat4`, column-major. `181 × 64`. |
| 4 | One morph weight. This export has zero targets, so the stored value is `0`. A later export with `N` targets writes `N` floats, one per shape, in mesh order. |
| 40 | Push constants, ten `uint`s, packed with no padding. |

The push constant, in order:

| Offset | Field | Live value |
|---|---|---|
| 0 | `slot_base` | 4096. Artifact clouds occupy the slots below this. |
| 4 | `splat_count` | 50000 |
| 8 | `vert_count` | 14517 |
| 12 | `tri_count` | 26756 |
| 16 | `joint_count` | 181. A matrix index past this is ignored. |
| 20 | `morph_count` | 0 |
| 24 | `owner_id` | 1 |
| 28 | `frame` | The avatar frame counter. |
| 32 | `flags` | `ACTIVE` (bit 0) and `USE_SOFT_GAUSSIAN_FALLOFF` (bit 2). The value is 5. |
| 36 | `density` | 255. The projection shader reads the low byte of `padding` as a keep-probability. 255 keeps the splat. |

The dispatch is `ceil(50000 / 256)` groups of 256 threads, one thread
per bound sample. A host-write barrier precedes the dispatch. A
shader-write barrier follows it, so the projection dispatch in the
same queue submit sees the new cloud.

## What already resides on the device

Uploaded once, at process start, from the mesh, the rig, and the
splatbind.

| Binding | Buffer | This export |
|---|---|---|
| 0 | Rest position, `vec4` per vertex, `w = 0` | 14,517 × 16 = 232,272 bytes |
| 1 | Joint indices, `uvec4` per vertex, four influences | 232,272 bytes |
| 2 | Joint weights, `vec4` per vertex | 232,272 bytes |
| 3 | Triangle indices, `uint` | 26,756 × 3 × 4 = 321,072 bytes |
| 4 | Splatbind record, 32 bytes | 50,000 × 32 = 1,600,000 bytes |
| 5 | Rest triangle frame, three `vec4`s (`e1`, `e2`, normal) | 26,756 × 48 = 1,284,288 bytes |
| 6 | Per-triangle color, `vec4`, the joint palette | 26,756 × 16 = 428,096 bytes |
| 7 | Morph deltas, `vec4` per vertex per target | One unused `vec4` on this export. |
| 8 | Morph weights | The 4-byte buffer rewritten every tick. |
| 9 | Skin matrices | The 11,584-byte buffer rewritten every tick. |
| 10 | `AnimatedSplat` array, the pipeline's dynamic cloud | The dispatch writes the avatar range. |

A splatbind record is `tri: uint`, `b1: float`, `b2: float`, then three
offset floats and two pads. The third barycentric coordinate is
`max(1 − b1 − b2, 0)` in the shader. The offset is
`(along the normal, along e1, along e2)`.

## What one thread writes

The thread skins the record's three vertices, builds one triangle
frame, and reconstructs one Gaussian. Skinning matches
`ProxyMesh::skin`. Each morph weight scales that target's delta onto
the rest position, then the four influences blend the skin matrices.
The blended point is divided by the summed weight. A vertex with no
positive weight stays at the morphed rest position.

The frame matches `Reconstructor::reconstruct`. `e1` is the unit edge
from vertex 0 to vertex 1. The normal is the unit cross product of
that edge with the edge to vertex 2. `e2` is the unit cross product of
the normal with `e1`. A degenerate triangle keeps the posed
barycentric point and takes `e1`, `e2`, and the normal from the rest
frame stored at binding 5. The sample position is the barycentric
point plus the record's offset in that frame. The rotation is the
quaternion of those three columns, stored `(w, x, y, z)`, which is
`GaussianSplat.rotation`.

A non-finite position or rotation is replaced by the rest-pose
barycentric point, the identity quaternion `(1, 0, 0, 0)`, and no
offset.

The 96-byte record written at `slot_base + id`:

| Field | Bytes | Value from this dispatch |
|---|---|---|
| `position_and_confidence` | 16 | Posed `xyz`, and `w = 1`. That `w` is a confidence. Radius is `base_splat_scale` in the projection uniform, 0.022 m, times focal length over depth. |
| `rotation` | 16 | Triangle-frame quaternion, `(w, x, y, z)`. |
| `color` | 16 | The triangle's palette color. The disc shader shows it when `PRESENCE_APPEARANCE_BAKE` was set at process start. Otherwise the fragment samples the screen or the webcam. |
| `joint_ids` | 16 | `(0, 0, 0, 0)` |
| `weights` | 16 | `(1, 0, 0, 0)` |
| `owner_id` | 4 | The push constant. |
| `last_visible_frame` | 4 | The push constant. |
| `flags` | 4 | 5 |
| `padding` | 4 | 255 |

Fifty thousand of those records are 4,800,000 bytes, written by the
device into the dynamic cloud. Joint 0 with weight 1 is a rigid
binding. The projection shader runs `blend_bones` against the 64-slot
palette. Bone 0 of that palette is the identity dual quaternion
written at pipeline startup, so the blend leaves the posed point where
the expand put it. The sample was rebuilt on the deformed triangle.

## The check

Before the live flag is set, `AvatarExpand::check` runs three poses
through the CPU oracle and through this dispatch, and compares all
50,000 splats. The poses are a breath, a side point with a quarter
turn of yaw, and a fully open jaw. Position error is the max absolute
component. Rotation agreement is the absolute dot product. The accept
limits in the binary are `1e-3` and `0.999`. The Iris Xe run printed
at startup measured `|dp| = 3.576e-7` and a dot product of 1 on each
of the three, with every record rigid, flagged, and colored as the
oracle colored it, and 50,000 discs projected.

`deform.rs` is the definition of a correct cloud. If the check fails,
the CPU path remains the one `tick_avatar` runs. If the first live
projection returns fewer than 1000 discs, that frame is drawn from
`evaluate` and `upload`, and the live flag is cleared.

With the figure breathing, after this dispatch was the live path, the
process sat near 3% of one core. Sampling the clips is a small part of
that. The skin of 14,517 vertices and the scatter of 50,000 samples
are the work the device now does.
