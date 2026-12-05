"""Presence stage peer.

Reads ``PSTG`` and ``PSTF`` datagrams from ``stage.sock`` and draws one screen
plane, one heat texture, and up to three mark quads. Importing this module
does not import ``pxr`` and does not open a socket. Kit, when it is present,
calls :func:`apply` once per tick inside one USD change block.

The heat is the grid from the present fence, published at most ten times a
second, so it is already a frame or two behind the marks it was stamped with.
"""

import json
import math
import os
import select
import socket
import sys
import threading
import time

# A refused connect, and a dropped peer, wait this long before the next connect.
RETRY_S = 1.0
# How long the reader sleeps when the socket has nothing queued.
POLL_S = 0.2
# Larger than a 192 by 108 heat grid encoded as JSON.
RECV_BYTES = 1 << 20
MARKS = 3

# One line for the first datagram this process cannot use. Tests reset it.
_skip_logged = False
_skip_lock = threading.Lock()


def plane_point(u, v, aspect_h):
    """Map a screen UV to the plane. ``+X`` is the viewer's right, ``+Y`` is up.

    ``aspect_h`` is ``screenH / screenW``. The plane is one unit wide.
    """
    return (u - 0.5, (0.5 - v) * aspect_h)


def heat_index(cols, col, row):
    """Texel ``(col, row)`` in a row-major grid. Row 0 is the top, ``v = 0``."""
    return row * cols + col


class HeatTexture:
    """Float grid written in place. A new list is allocated only when the shape changes."""

    def __init__(self):
        self.cols = 0
        self.rows = 0
        self.values = []

    def write(self, cols, rows, values):
        count = cols * rows
        if self.cols != cols or self.rows != rows or len(self.values) != count:
            self.values = [0.0] * count
            self.cols = cols
            self.rows = rows
        stored = self.values
        for index in range(count):
            stored[index] = float(values[index])

    def clear(self):
        stored = self.values
        for index in range(len(stored)):
            stored[index] = 0.0

    def texel(self, col, row):
        return self.values[heat_index(self.cols, col, row)]


class MarkQuad:
    def __init__(self):
        self.visible = False
        self.corners = None


class Plane:
    """Stand-in for the USD prims. Tests read this. Kit uses :class:`PxrPlane`."""

    def __init__(self):
        self.screen_w = 1.0
        self.screen_h = 0.5625
        self.heat = HeatTexture()
        self.marks = [MarkQuad() for _ in range(MARKS)]
        self.look_at = (0.0, 0.0)
        self.seat = (0.0, 0.0)
        self.heat_writes = 0

    def set_screen(self, width, height):
        self.screen_w = width
        self.screen_h = height

    def write_heat(self, cols, rows, values):
        self.heat.write(cols, rows, values)
        self.heat_writes += 1

    def clear_heat(self):
        self.heat.clear()

    def show_mark(self, index, corners):
        mark = self.marks[index]
        mark.visible = True
        mark.corners = corners

    def hide_mark(self, index):
        mark = self.marks[index]
        mark.visible = False
        mark.corners = None

    def set_look_at(self, x, y):
        self.look_at = (x, y)

    def set_seat(self, x, y):
        self.seat = (x, y)


PLANE = Plane()


class Mailbox:
    """Newest ``PSTG``, newest ``PSTF``, and a disconnect flag. No socket of its own."""

    def __init__(self):
        self._lock = threading.Lock()
        self._pstg = None
        self._pstf = None
        self._disconnected = False

    def offer(self, raw):
        kind, obj = decode_datagram(raw)
        if kind == "skip":
            return
        with self._lock:
            if kind == "pstg":
                self._pstg = obj
                # A grid means the peer is back. A mouth event does not.
                self._disconnected = False
            elif kind == "pstf":
                self._pstf = obj

    def mark_disconnected(self):
        with self._lock:
            self._disconnected = True

    def peek(self):
        with self._lock:
            return self._pstg, self._pstf, self._disconnected


def decode_datagram(raw):
    """Return ``("pstg"|"pstf", obj)`` or ``("skip", None)``.

    A skip leaves the mailbox as it was, so ``sampledNs`` is not refreshed.
    """
    if isinstance(raw, bytes):
        try:
            text = raw.decode("utf-8")
        except UnicodeDecodeError:
            _log_skip("[stage] skipping a datagram that did not decode")
            return "skip", None
    else:
        text = raw
    try:
        obj = json.loads(text)
    except json.JSONDecodeError:
        _log_skip("[stage] skipping a datagram that did not decode")
        return "skip", None
    if not isinstance(obj, dict):
        _log_skip("[stage] skipping a datagram that did not decode")
        return "skip", None
    magic = obj.get("magic")
    version = obj.get("version")
    if magic not in ("PSTG", "PSTF") or type(version) is not int or version != 1:
        _log_skip(f"[stage] skipping datagram magic={magic} version={version}")
        return "skip", None
    if magic == "PSTF":
        return "pstf", obj
    if not _pstg_ok(obj):
        _log_skip("[stage] skipping a datagram that did not decode")
        return "skip", None
    return "pstg", obj


def _pstg_ok(obj):
    if type(obj.get("hidden")) is not bool:
        return False
    if _whole(obj.get("sampledNs")) is None or _whole(obj.get("ttlMs")) is None:
        return False
    screen_w = _whole(obj.get("screenW"))
    screen_h = _whole(obj.get("screenH"))
    if screen_w is None or screen_h is None or screen_w < 1 or screen_h < 1:
        return False
    heat = obj.get("heat")
    if not isinstance(heat, dict):
        return False
    cols = _whole(heat.get("cols"))
    rows = _whole(heat.get("rows"))
    values = heat.get("values")
    if cols is None or rows is None or cols < 1 or rows < 1 or not isinstance(values, list):
        return False
    if not obj["hidden"]:
        if len(values) != cols * rows:
            return False
        for value in values:
            if _number(value) is None:
                return False
    marks = obj.get("marks")
    if not isinstance(marks, list):
        return False
    for mark in marks:
        if not isinstance(mark, dict):
            return False
        for key in ("u", "v", "w", "h"):
            if _number(mark.get(key)) is None:
                return False
    return True


def _whole(value):
    if type(value) is not int or value < 0:
        return None
    return value


def _number(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    if isinstance(value, float) and not math.isfinite(value):
        return None
    return value


def _log_skip(line):
    global _skip_logged
    with _skip_lock:
        if _skip_logged:
            return
        _skip_logged = True
    print(line, file=sys.stderr)


def _stale(pstg, now_ns):
    """True when ``sampledNs`` is older than ``ttlMs`` on ``CLOCK_MONOTONIC``.

    CPython on Linux takes ``time.monotonic_ns`` from that clock.
    """
    age = now_ns - pstg["sampledNs"]
    return age > pstg["ttlMs"] * 1_000_000


def mark_corners(mark, aspect_h):
    u = float(mark["u"])
    v = float(mark["v"])
    w = float(mark["w"])
    h = float(mark["h"])
    return (
        plane_point(u, v, aspect_h),
        plane_point(u + w, v, aspect_h),
        plane_point(u + w, v + h, aspect_h),
        plane_point(u, v + h, aspect_h),
    )


def clear_plane(stage):
    """Drop the heat, hide the three quads, and return both targets to the origin.

    AO3 writes jaw 0 and talking false on this same clear. This ticket does not.
    """
    stage.clear_heat()
    for index in range(MARKS):
        stage.hide_mark(index)
    stage.set_look_at(0.0, 0.0)
    stage.set_seat(0.0, 0.0)


def _paint(stage, pstg):
    """Draw one visible grid. The look-at, the seat, the jaw, and talking stay put."""
    aspect = pstg["screenH"] / pstg["screenW"]
    stage.set_screen(1.0, aspect)
    heat = pstg["heat"]
    stage.write_heat(heat["cols"], heat["rows"], heat["values"])
    marks = pstg["marks"]
    for index in range(MARKS):
        if index < len(marks):
            stage.show_mark(index, mark_corners(marks[index], aspect))
        else:
            stage.hide_mark(index)


def apply(mailbox, stage=None, now_ns=None):
    """Paint the newest snapshot. This function does no socket I/O.

    ``stage`` defaults to the module stand-in. The Kit tick passes a
    :class:`PxrPlane`. ``now_ns`` defaults to ``time.monotonic_ns()``.
    """
    stage = PLANE if stage is None else stage
    if now_ns is None:
        now_ns = time.monotonic_ns()
    pstg, _pstf, disconnected = mailbox.peek()
    if disconnected:
        clear_plane(stage)
        return
    if pstg is None:
        return
    if pstg["hidden"] or _stale(pstg, now_ns):
        clear_plane(stage)
        return
    _paint(stage, pstg)


def stage_socket_path(env=None):
    """``PRESENCE_STAGE_SOCKET`` when it is non-empty, else the runtime dir.

    An unset ``XDG_RUNTIME_DIR`` uses ``/tmp``, which is where the daemon
    binds when that variable is unset. A custom presence socket needs
    ``PRESENCE_STAGE_SOCKET`` set to the same path the daemon bound.
    """
    env = os.environ if env is None else env
    override = env.get("PRESENCE_STAGE_SOCKET")
    if override:
        return override
    runtime = env.get("XDG_RUNTIME_DIR") or "/tmp"
    return f"{runtime}/pachakutech/stage.sock"


def drain(conn, mailbox):
    """Read every datagram already queued. True when the peer has hung up."""
    while True:
        try:
            packet = conn.recv(RECV_BYTES)
        except BlockingIOError:
            return False
        except InterruptedError:
            continue
        if not packet:
            mailbox.mark_disconnected()
            return True
        mailbox.offer(packet)


def _connect(path):
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    try:
        sock.settimeout(1.0)
        sock.connect(path)
        sock.setblocking(False)
    except Exception:
        sock.close()
        raise
    return sock


def reader_loop(mailbox, env=None, stop=None, *, connect=None, pause=None):
    """Connect, keep the newest datagram of each kind, and retry a refusal.

    ``connect`` and ``pause`` are seams for the tests. The running peer uses
    a real ``SOCK_SEQPACKET`` connect and ``stop.wait``.
    """
    if stop is None:
        stop = threading.Event()
    connect = _connect if connect is None else connect
    pause = stop.wait if pause is None else pause
    path = stage_socket_path(env)
    while not stop.is_set():
        try:
            conn = connect(path)
        except OSError:
            if pause(RETRY_S):
                return
            continue
        try:
            while not stop.is_set():
                try:
                    readable, _, _ = select.select([conn], [], [], POLL_S)
                except OSError:
                    mailbox.mark_disconnected()
                    break
                if stop.is_set():
                    break
                if not readable:
                    continue
                try:
                    if drain(conn, mailbox):
                        break
                except OSError:
                    mailbox.mark_disconnected()
                    break
        finally:
            conn.close()
        if pause(RETRY_S):
            return


def start_reader(mailbox, env=None):
    stop = threading.Event()
    thread = threading.Thread(
        target=reader_loop,
        args=(mailbox,),
        kwargs={"env": env, "stop": stop},
        name="stage-peer",
        daemon=True,
    )
    thread.start()
    mailbox.reader_stop = stop
    mailbox.reader_thread = thread
    return mailbox


def kit_tick(mailbox, plane):
    """One Kit update. ``apply`` runs inside one USD change block."""
    from pxr import Sdf

    with Sdf.ChangeBlock():
        apply(mailbox, plane)


def install(env=None):
    """Start the reader. Under Kit, subscribe the update stream to :func:`kit_tick`."""
    mailbox = Mailbox()
    start_reader(mailbox, env=env)
    try:
        import omni.kit.app
        import omni.usd
    except ImportError:
        return mailbox
    usd_stage = omni.usd.get_context().get_stage()
    if usd_stage is None:
        print("[stage] Kit has no stage open; open stage.usda.", file=sys.stderr)
        return mailbox
    plane = PxrPlane(usd_stage)
    stream = omni.kit.app.get_app().get_update_event_stream()
    mailbox.kit_subscription = stream.create_subscription_to_pop(
        lambda _event: kit_tick(mailbox, plane),
        name="presence-stage",
    )
    return mailbox


class PxrPlane:
    """USD writes for the same methods :class:`Plane` implements.

    Constructing this class does not import ``pxr``. The methods do, and only
    the Kit tick calls them.
    """

    def __init__(self, usd_stage):
        self.stage = usd_stage
        self._missing = set()

    def _prim(self, path):
        prim = self.stage.GetPrimAtPath(path)
        if not prim or not prim.IsValid():
            if path not in self._missing:
                self._missing.add(path)
                print(f"[stage] {path} is not on this stage", file=sys.stderr)
            return None
        return prim

    def set_screen(self, width, height):
        prim = self._prim("/World/Screen")
        if prim is None:
            return
        half_w = width / 2.0
        half_h = height / 2.0
        _set_points(
            prim,
            [(-half_w, -half_h, 0.0), (half_w, -half_h, 0.0), (half_w, half_h, 0.0), (-half_w, half_h, 0.0)],
        )

    def write_heat(self, cols, rows, values):
        prim = self._prim("/World/Heat")
        if prim is None:
            return
        _set_int(prim, "inputs:cols", cols)
        _set_int(prim, "inputs:rows", rows)
        _set_floats(prim, "inputs:values", values)

    def clear_heat(self):
        prim = self._prim("/World/Heat")
        if prim is None:
            return
        attr = prim.GetAttribute("inputs:values")
        if not attr or not attr.IsValid():
            return
        current = attr.Get()
        if not current:
            return
        _set_floats(prim, "inputs:values", [0.0] * len(current))

    def show_mark(self, index, corners):
        prim = self._prim(f"/World/Mark_{index}")
        if prim is None:
            return
        _set_points(prim, [(x, y, 0.0) for x, y in corners])
        _set_visibility(prim, True)

    def hide_mark(self, index):
        prim = self._prim(f"/World/Mark_{index}")
        if prim is None:
            return
        _set_visibility(prim, False)

    def set_look_at(self, x, y):
        self._set_xy("/World/LookAtTarget", x, y)

    def set_seat(self, x, y):
        self._set_xy("/World/Seat", x, y)

    def _set_xy(self, path, x, y):
        prim = self._prim(path)
        if prim is None:
            return
        from pxr import Gf

        attr = prim.GetAttribute("xformOp:translate")
        if not attr or not attr.IsValid():
            from pxr import UsdGeom

            UsdGeom.Xformable(prim).AddTranslateOp().Set(Gf.Vec3d(x, y, 0.0))
            return
        attr.Set(Gf.Vec3d(x, y, 0.0))


def _set_points(prim, triples):
    from pxr import Gf, UsdGeom, Vt

    UsdGeom.Mesh(prim).GetPointsAttr().Set(Vt.Vec3fArray([Gf.Vec3f(*point) for point in triples]))


def _set_floats(prim, name, values):
    from pxr import Sdf, Vt

    attr = prim.GetAttribute(name)
    if not attr or not attr.IsValid():
        attr = prim.CreateAttribute(name, Sdf.ValueTypeNames.FloatArray, custom=True)
    attr.Set(Vt.FloatArray([float(value) for value in values]))


def _set_int(prim, name, value):
    from pxr import Sdf

    attr = prim.GetAttribute(name)
    if not attr or not attr.IsValid():
        attr = prim.CreateAttribute(name, Sdf.ValueTypeNames.Int, custom=True)
    attr.Set(int(value))


def _set_visibility(prim, visible):
    from pxr import UsdGeom

    UsdGeom.Imageable(prim).GetVisibilityAttr().Set("inherited" if visible else "invisible")


def main():
    mailbox = install()
    if getattr(mailbox, "kit_subscription", None) is None:
        print(
            "[stage] Kit is not loaded. Open stage.usda in Kit and call snapshot.install().",
            file=sys.stderr,
        )
        try:
            while True:
                time.sleep(3600)
        except KeyboardInterrupt:
            mailbox.reader_stop.set()


if __name__ == "__main__":
    main()
