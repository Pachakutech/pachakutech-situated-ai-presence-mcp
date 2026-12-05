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

`/World/LookAtTarget` and `/World/Seat` sit at the plane center. This ticket does not move them. `/World/Presence` carries `presence:talking` (false) and `presence:jawOpen` (0). This ticket does not write them.

The heat is the grid from the present fence, published at most ten times a second, so it is already a frame or two behind the marks it was stamped with.

## How a tick runs

A reader thread connects to `PRESENCE_STAGE_SOCKET` when that variable is non-empty. Otherwise it uses `$XDG_RUNTIME_DIR/pachakutech/stage.sock`, or `/tmp/pachakutech/stage.sock` when `XDG_RUNTIME_DIR` is unset. The socket is `SOCK_SEQPACKET`. Each `recv` is one JSON object. The mailbox keeps the newest `PSTG` and the newest `PSTF`. A burst of grids becomes one snapshot. A refused connection retries every second on that thread. `PSTF` is stored for the mouth ticket and does not change the texture.

`apply(mailbox)` does no socket I/O. Under Kit it runs once per update, inside one USD change block. A `hidden` snapshot, a snapshot whose `sampledNs` is older than `ttlMs` against `time.monotonic_ns()`, and a disconnect all clear the texture, hide the three mark quads, and return the seat and the look-at prim to the origin. The subtraction uses `CLOCK_MONOTONIC`, which is what CPython reads on Linux. A datagram whose magic is neither `PSTG` nor `PSTF`, or whose version is not 1, is skipped with one log line. A decode error leaves the previous mailbox entry in place.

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
