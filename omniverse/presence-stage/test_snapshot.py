"""AO2, AO3, and AO5. System Python. This file does not import pxr."""

import json
import math
import os
import socket
import sys
import tempfile
import threading
import time
import unittest
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import snapshot


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
PRIM_PATHS = [
    "/World/Screen",
    "/World/Heat",
    "/World/Mark_0",
    "/World/Mark_1",
    "/World/Mark_2",
    "/World/LookAtTarget",
    "/World/Seat",
    "/World/Presence",
]


def usda_prim_paths(text):
    paths = []
    stack = []
    for raw in text.splitlines():
        line = raw.split("#", 1)[0]
        index = 0
        while index < len(line):
            if line.startswith("def ", index):
                rest = line[index:]
                open_quote = rest.find('"')
                close_quote = rest.find('"', open_quote + 1)
                if open_quote < 0 or close_quote < 0:
                    break
                stack.append(rest[open_quote + 1 : close_quote])
                paths.append("/" + "/".join(stack))
                index += close_quote + 1
                continue
            if line[index] == "}":
                if stack:
                    stack.pop()
            index += 1
    return paths


def pstg(
    seq=1,
    values=None,
    hidden=False,
    sampled_ns=None,
    ttl_ms=8000,
    marks=None,
    cols=2,
    rows=2,
    aim=None,
    seat_uv=(0.5, 0.5),
    talking=False,
    gesture_theta=0.0,
    gesture_yaw=0.0,
):
    if values is None:
        values = [1, 0, 0, 0]
    if sampled_ns is None:
        sampled_ns = time.monotonic_ns()
    if marks is None:
        marks = [
            {"id": "m", "u": 0, "v": 0, "w": 1, "h": 1, "x": 0, "y": 0, "pixelW": 1920, "pixelH": 1080}
        ]
    body = {
        "magic": "PSTG",
        "version": 1,
        "seq": seq,
        "frame": seq,
        "sampledNs": sampled_ns,
        "ttlMs": ttl_ms,
        "hidden": hidden,
        "screenW": 1920,
        "screenH": 1080,
        "heat": {
            "cols": cols,
            "rows": rows,
            "cellPx": 40,
            "values": [] if hidden else values,
        },
        "marks": [] if hidden else marks,
        "seat": {"x": 850, "y": 430, "edge": 220, "u": seat_uv[0], "v": seat_uv[1]},
        "aim": aim,
        "talking": talking,
        "gestureTheta": gesture_theta,
        "gestureYaw": gesture_yaw,
        "presenceId": None,
    }
    return json.dumps(body).encode()


def pstf(clip=7, cues=None, duration=0.5, ended=False, origin=1, latency=0, fade=0.06):
    if cues is None:
        cues = [{"start": 0.0, "end": 0.5, "jaw": 0.85, "shape": "a"}]
    body = {
        "magic": "PSTF",
        "version": 1,
        "seq": 1,
        "clip": clip,
        "ended": ended,
        "playheadOriginNs": origin,
        "latencyNs": latency,
        "durationS": duration,
        "fadeS": fade,
        "cues": cues,
    }
    return json.dumps(body).encode()


def _dist(point):
    return math.hypot(point[0], point[1])


def _settle(box, stage, now, frames=240, dt=1.0 / 60.0):
    for _ in range(frames):
        snapshot.apply(box, stage, now_ns=now, dt=dt)


class Burst:
    def __init__(self, packets):
        self.packets = list(packets)
        self.calls = 0

    def recv(self, _size):
        self.calls += 1
        if not self.packets:
            raise BlockingIOError()
        return self.packets.pop(0)


class Ao2Plane(unittest.TestCase):
    def setUp(self):
        snapshot._skip_logged = False

    def test_ao2_1_plane_point(self):
        self.assertNotIn("pxr", sys.modules)
        self.assertEqual(snapshot.plane_point(0, 0, 0.5625), (-0.5, 0.28125))
        self.assertEqual(snapshot.plane_point(1, 1, 0.5625), (0.5, -0.28125))
        self.assertEqual(snapshot.plane_point(0.5, 0.5, 0.5625), (0.0, 0.0))

    def test_ao2_2_stage_usda_prims(self):
        text = (HERE / "stage.usda").read_text()
        paths = usda_prim_paths(text)
        for path in PRIM_PATHS:
            self.assertIn(path, paths)
        self.assertIn("custom bool presence:talking = false", text)
        self.assertIn("custom float presence:jawOpen = 0", text)
        self.assertEqual(text.count("xformOp:translate = (0, 0, 0)"), 2)

    def test_ao2_3_heat_texel_and_pstf_is_stored(self):
        now = time.monotonic_ns()
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(seq=1, values=[1, 0, 0, 0], sampled_ns=now))
        snapshot.apply(box, stage, now_ns=now)
        unpacked = stage.heat.values
        self.assertEqual(unpacked[snapshot.heat_index(2, 0, 0)], 1)
        self.assertEqual(unpacked[snapshot.heat_index(2, 1, 0)], 0)
        self.assertEqual(unpacked[snapshot.heat_index(2, 0, 1)], 0)
        self.assertEqual(stage.heat.texel(0, 0), 1)
        self.assertEqual(stage.screen_w, 1.0)
        self.assertEqual(stage.screen_h, 0.5625)
        self.assertEqual(
            stage.marks[0].corners,
            ((-0.5, 0.28125), (0.5, 0.28125), (0.5, -0.28125), (-0.5, -0.28125)),
        )
        self.assertFalse(stage.marks[1].visible)
        self.assertFalse(stage.marks[2].visible)

        box.offer(pstg(seq=2, values=[0.25, 0, 0, 1], sampled_ns=now))
        snapshot.apply(box, stage, now_ns=now)
        self.assertIs(stage.heat.values, unpacked)
        self.assertEqual(stage.heat.texel(0, 0), 0.25)

        box.offer(pstg(seq=3, values=[0.5], cols=1, rows=1, marks=[], sampled_ns=now))
        snapshot.apply(box, stage, now_ns=now)
        self.assertIsNot(stage.heat.values, unpacked)
        self.assertEqual(stage.heat.texel(0, 0), 0.5)

        writes = stage.heat_writes
        held = stage.heat.values
        box.offer(pstf())
        snapshot.apply(box, stage, now_ns=now)
        self.assertEqual(box.peek()[1]["clip"], 7)
        self.assertIs(stage.heat.values, held)
        self.assertEqual(stage.heat.texel(0, 0), 0.5)
        # The stored PSTG is painted again. The PSTF does not allocate a texture.
        self.assertEqual(stage.heat_writes, writes + 1)
        self.assertEqual(len(stage.heat.values), 1)

        mouth_only = snapshot.Mailbox()
        quiet = snapshot.Plane()
        mouth_only.offer(pstf(clip=3))
        snapshot.apply(mouth_only, quiet, now_ns=now)
        self.assertEqual(quiet.heat_writes, 0)
        self.assertEqual(quiet.heat.values, [])

    def test_ao2_5_one_snapshot_and_apply_does_no_socket_io(self):
        now = time.monotonic_ns()
        packets = [pstg(seq=i, values=[i, 0, 0, 0], marks=[], sampled_ns=now) for i in range(100)]
        burst = Burst(packets)
        box = snapshot.Mailbox()
        self.assertFalse(snapshot.drain(burst, box))
        self.assertEqual(box.peek()[0]["seq"], 99)
        calls_after_drain = burst.calls

        stage = snapshot.Plane()
        stage.look_at = (0.4, -0.2)
        stage.seat = (0.2, 0.1)

        def trap(*_args, **_kwargs):
            raise AssertionError("apply opened a socket")

        original = socket.socket
        socket.socket = trap
        try:
            snapshot.apply(box, stage, now_ns=now)
        finally:
            socket.socket = original

        self.assertEqual(burst.calls, calls_after_drain)
        self.assertEqual(stage.heat_writes, 1)
        self.assertEqual(stage.heat.texel(0, 0), 99)
        self.assertEqual(stage.look_at, (0.4, -0.2))
        self.assertEqual(stage.seat, (0.2, 0.1))
        for fn in (snapshot.apply, snapshot._paint, snapshot.clear_plane):
            self.assertNotIn("socket", fn.__code__.co_names)
            self.assertNotIn("recv", fn.__code__.co_names)
            self.assertNotIn("connect", fn.__code__.co_names)
        source = (HERE / "snapshot.py").read_text()
        self.assertNotIn("presence.sock", source)

    def test_ao2_5_live_reader_keeps_the_last(self):
        now = time.monotonic_ns()
        with tempfile.TemporaryDirectory(prefix="pstg-") as directory:
            path = str(Path(directory) / "stage.sock")
            listener = socket.socket(socket.AF_UNIX, socket.SOCK_SEQPACKET)
            listener.bind(path)
            listener.listen(4)
            listener.settimeout(3)
            box = snapshot.Mailbox()
            stop = threading.Event()
            thread = threading.Thread(
                target=snapshot.reader_loop,
                args=(box,),
                kwargs={"env": {"PRESENCE_STAGE_SOCKET": path}, "stop": stop},
                name="stage-peer-test",
                daemon=True,
            )
            thread.start()
            try:
                conn, _addr = listener.accept()
                conn.settimeout(2)
                for seq in range(100):
                    conn.send(pstg(seq=seq, values=[seq, 0, 0, 0], marks=[], sampled_ns=now))
                deadline = time.monotonic() + 3
                while time.monotonic() < deadline:
                    got, _face, down = box.peek()
                    if got is not None and got["seq"] == 99 and not down:
                        break
                    time.sleep(0.01)
                else:
                    self.fail("reader did not keep seq 99")
                stage = snapshot.Plane()
                snapshot.apply(box, stage, now_ns=now)
                self.assertEqual(stage.heat_writes, 1)
                self.assertEqual(stage.heat.texel(0, 0), 99)
            finally:
                stop.set()
                try:
                    conn.close()
                except UnboundLocalError:
                    pass
                listener.close()
                thread.join(timeout=2)
            self.assertFalse(thread.is_alive())

    def test_ao2_5_refused_connection_retries_every_second(self):
        pauses = []
        attempts = []

        def connect(path):
            attempts.append(path)
            raise ConnectionRefusedError(path)

        def pause(seconds):
            pauses.append(seconds)
            return len(pauses) >= 2

        snapshot.reader_loop(
            snapshot.Mailbox(),
            env={"PRESENCE_STAGE_SOCKET": "/tmp/presence-stage-missing.sock"},
            stop=threading.Event(),
            connect=connect,
            pause=pause,
        )
        self.assertEqual(attempts, ["/tmp/presence-stage-missing.sock", "/tmp/presence-stage-missing.sock"])
        self.assertEqual(pauses, [1.0, 1.0])

    def test_ao2_5_socket_path(self):
        self.assertEqual(
            snapshot.stage_socket_path({"PRESENCE_STAGE_SOCKET": "/tmp/custom.sock"}),
            "/tmp/custom.sock",
        )
        self.assertEqual(
            snapshot.stage_socket_path({"PRESENCE_STAGE_SOCKET": "", "XDG_RUNTIME_DIR": "/run/user/1"}),
            "/run/user/1/pachakutech/stage.sock",
        )
        self.assertEqual(snapshot.stage_socket_path({}), "/tmp/pachakutech/stage.sock")

    def test_ao2_6_hidden_stale_and_nope(self):
        now = 10_000_000_000
        fresh_ns = now
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(
            pstg(
                seq=1,
                values=[1, 0, 0, 0],
                sampled_ns=fresh_ns,
                marks=[{"id": "m", "u": 0, "v": 0, "w": 0.2, "h": 0.1, "x": 0, "y": 0, "pixelW": 10, "pixelH": 10}],
            )
        )
        stage.look_at = (0.4, -0.2)
        stage.seat = (0.2, 0.1)
        snapshot.apply(box, stage, now_ns=now)
        held = stage.heat.values
        self.assertTrue(stage.marks[0].visible)
        self.assertEqual(stage.look_at, (0.4, -0.2))

        hidden = snapshot.Mailbox()
        hidden.offer(pstg(seq=2, hidden=True, sampled_ns=fresh_ns))
        # The clear has to put back targets that a later ticket may have moved.
        stage.look_at = (0.4, -0.2)
        stage.seat = (0.2, 0.1)
        snapshot.apply(hidden, stage, now_ns=now)
        self.assertIs(stage.heat.values, held)
        self.assertEqual(stage.heat.texel(0, 0), 0)
        self.assertTrue(all(value == 0 for value in stage.heat.values))
        self.assertTrue(all(not mark.visible for mark in stage.marks))
        self.assertEqual(stage.look_at, (0.0, 0.0))
        self.assertEqual(stage.seat, (0.0, 0.0))

        stale_box = snapshot.Mailbox()
        stage.write_heat(2, 2, [1, 0, 0, 0])
        stage.show_mark(0, ((0, 0), (0, 0), (0, 0), (0, 0)))
        stage.look_at = (0.3, 0.3)
        stage.seat = (-0.2, 0.2)
        held = stage.heat.values
        ttl_ms = 8000
        stale_ns = now - ttl_ms * 1_000_000 - 1
        stale_box.offer(pstg(seq=3, values=[1, 0, 0, 0], sampled_ns=stale_ns, ttl_ms=ttl_ms))
        snapshot.apply(stale_box, stage, now_ns=now)
        self.assertIs(stage.heat.values, held)
        self.assertEqual(stage.heat.texel(0, 0), 0)
        self.assertTrue(all(not mark.visible for mark in stage.marks))
        self.assertEqual(stage.look_at, (0.0, 0.0))
        self.assertEqual(stage.seat, (0.0, 0.0))

        # Exactly ttlMs old is still fresh. Older than ttlMs is the clear above.
        edge = snapshot.Mailbox()
        edge_stage = snapshot.Plane()
        edge.offer(pstg(seq=4, values=[1, 0, 0, 0], sampled_ns=now - ttl_ms * 1_000_000, ttl_ms=ttl_ms))
        snapshot.apply(edge, edge_stage, now_ns=now)
        self.assertEqual(edge_stage.heat.texel(0, 0), 1)
        self.assertTrue(edge_stage.marks[0].visible)

        previous = box.peek()[0]
        stderr = StringIO()
        with redirect_stderr(stderr):
            box.offer(b'{"magic":"NOPE","version":1}')
            box.offer(b'{"magic":"PSTG","version":2}')
        snapshot.apply(box, stage, now_ns=now)
        self.assertIs(box.peek()[0], previous)
        self.assertEqual(previous["sampledNs"], fresh_ns)
        self.assertEqual(stderr.getvalue().count("[stage]"), 1)
        self.assertEqual(stage.heat.texel(0, 0), 1)
        self.assertTrue(stage.marks[0].visible)

        broken = json.loads(pstg(seq=1, values=[1, 0, 0, 0], sampled_ns=fresh_ns))
        broken["heat"]["values"] = [1]
        before = box.peek()[0]
        box.offer(json.dumps(broken).encode())
        box.offer(b"{")
        self.assertIs(box.peek()[0], before)
        self.assertEqual(before["sampledNs"], fresh_ns)

    def test_disconnect_clears_like_a_tombstone(self):
        now = time.monotonic_ns()
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(seq=1, values=[1, 0, 0, 0], sampled_ns=now))
        snapshot.apply(box, stage, now_ns=now)
        self.assertEqual(stage.heat.texel(0, 0), 1)
        box.mark_disconnected()
        box.offer(pstf())
        stage.look_at = (0.2, 0.2)
        stage.seat = (0.1, -0.1)
        snapshot.apply(box, stage, now_ns=now)
        self.assertEqual(stage.heat.texel(0, 0), 0)
        self.assertTrue(all(not mark.visible for mark in stage.marks))
        self.assertEqual(stage.look_at, (0.0, 0.0))
        self.assertEqual(stage.seat, (0.0, 0.0))
        self.assertEqual(box.peek()[1]["clip"], 7)
        self.assertTrue(box.peek()[2])

    def test_package_does_not_run_or_ship_the_peer(self):
        package = json.loads((REPO / "package.json").read_text())
        self.assertFalse(any("omniverse" in entry for entry in package["files"]))
        script = package["scripts"]["build:daemon"]
        self.assertNotIn("omniverse", script)
        self.assertNotIn("snapshot", script)
        self.assertNotIn("python", script)
        self.assertFalse((HERE / "requirements.txt").exists())

    def test_import_does_not_start_a_reader_or_load_pxr(self):
        self.assertNotIn("pxr", sys.modules)
        self.assertNotIn("stage-peer", [thread.name for thread in threading.enumerate()])


ASPECT = 1080 / 1920
FADE_CUES = (
    {"start": 0.0, "end": 0.1, "jaw": 0.0, "shape": "X"},
    {"start": 0.1, "end": 0.5, "jaw": 0.85, "shape": "D"},
)


def _face_at(t, cues, duration, ended=False, latency_s=0.0):
    """Build a PSTF whose audio time is ``t`` when ``now_ns`` is ``T0``."""
    return pstf(
        cues=cues,
        duration=duration,
        ended=ended,
        origin=T0,
        latency=round(latency_s * 1_000_000_000),
    )


# Far enough past boot that a snapshot one ttl older still has a positive sampledNs.
T0 = 20_000_000_000


class Ao3Springs(unittest.TestCase):
    def test_ao3_1_look_at_settles_on_the_aim_and_one_frame_is_short(self):
        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(aim=aim, talking=False, sampled_ns=now))
        target = snapshot.plane_point(0.1, 0.1, ASPECT)
        self.assertEqual(snapshot.look_target(box.peek()[0]), target)
        snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0)
        moved = _dist(stage.look_at)
        self.assertGreater(moved, 0.0)
        self.assertLess(moved, _dist(target))
        _settle(box, stage, now)
        self.assertAlmostEqual(stage.look_at[0], target[0], places=6)
        self.assertAlmostEqual(stage.look_at[1], target[1], places=6)
        # Seat center stays the origin while the quiet aim is off to the corner.
        self.assertEqual(stage.seat, (0.0, 0.0))
        self.assertIs(stage.presence["presence:talking"], False)

        full = snapshot.Mailbox()
        full_stage = snapshot.Plane()
        full.offer(
            pstg(
                aim={"id": "full", "u": 0.0, "v": 0.0, "w": 1.0, "h": 1.0},
                sampled_ns=now,
            )
        )
        _settle(full, full_stage, now)
        self.assertEqual(full_stage.look_at, (0.0, 0.0))

        quiet = snapshot.Mailbox()
        quiet_stage = snapshot.Plane()
        quiet.offer(pstg(aim=None, seat_uv=(0.5, 0.5), talking=False, sampled_ns=now))
        _settle(quiet, quiet_stage, now)
        self.assertEqual(quiet_stage.look_at, (0.0, 0.0))

    def test_ao3_2_seat_settles_on_the_disc_center(self):
        now = T0
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(seat_uv=(0.0, 0.0), sampled_ns=now))
        target = snapshot.plane_point(0.0, 0.0, ASPECT)
        self.assertEqual(snapshot.seat_target(box.peek()[0]), target)
        self.assertEqual(target, (-0.5, 0.28125))
        snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0)
        self.assertGreater(_dist(stage.seat), 0.0)
        self.assertLess(_dist(stage.seat), _dist(target))
        _settle(box, stage, now, frames=239)
        self.assertAlmostEqual(stage.seat[0], target[0], places=6)
        self.assertAlmostEqual(stage.seat[1], target[1], places=6)

    def test_ao3_3_sample_jaw_matches_the_cue_curve(self):
        face = json.loads(_face_at(0.0, list(FADE_CUES), duration=0.5))
        self.assertEqual(snapshot.sample_jaw(face, 0.1), 0.0)
        self.assertAlmostEqual(snapshot.sample_jaw(face, 0.13), 0.425, places=6)
        self.assertAlmostEqual(snapshot.sample_jaw(face, 0.16), 0.85, places=6)

        ended = json.loads(_face_at(0.13, list(FADE_CUES), duration=0.5, ended=True))
        self.assertEqual(snapshot.sample_jaw(ended, 0.13), 0.0)

        one = [{"start": 0.0, "end": 0.5, "jaw": 0.85, "shape": "D"}]
        closed = json.loads(_face_at(0.5, one, duration=0.5, ended=False))
        self.assertEqual(snapshot.sample_jaw(closed, 0.5), 0.0)
        short = json.loads(_face_at(0.45, one, duration=0.4, ended=False))
        self.assertAlmostEqual(snapshot.sample_jaw(short, 0.45), 0.85, places=6)
        self.assertEqual(snapshot.sample_jaw(short, 0.5), 0.0)

        # Latency shifts the audio clock. 0.16 s of monotonic time minus 0.03 s is t = 0.13.
        stage = snapshot.Plane()
        box = snapshot.Mailbox()
        box.offer(pstg(talking=True, sampled_ns=T0))
        box.offer(_face_at(0.13, list(FADE_CUES), duration=0.5, latency_s=0.03))
        snapshot.apply(box, stage, now_ns=T0 + 160_000_000, dt=0)
        self.assertAlmostEqual(stage.presence["presence:jawOpen"], 0.425, places=6)
        self.assertIs(stage.presence["presence:talking"], True)
        self.assertEqual(
            set(stage.presence),
            {"presence:talking", "presence:jawOpen", "presence:gestureTheta", "presence:gestureYaw"},
        )

        # The clip bound closes the jaw. Talking stays the fresh PSTG boolean.
        quiet_gap = snapshot.Plane()
        gap = snapshot.Mailbox()
        gap.offer(pstg(talking=True, sampled_ns=T0))
        gap.offer(_face_at(0.5, one, duration=0.5, ended=False))
        snapshot.apply(gap, quiet_gap, now_ns=T0 + 500_000_000, dt=0)
        self.assertEqual(quiet_gap.presence["presence:jawOpen"], 0.0)
        self.assertIs(quiet_gap.presence["presence:talking"], True)

        # ended stores talking false even while the PSTG still says talking.
        stopped = snapshot.Plane()
        stop = snapshot.Mailbox()
        stop.offer(pstg(talking=True, sampled_ns=T0))
        stop.offer(_face_at(0.13, list(FADE_CUES), duration=0.5, ended=True))
        snapshot.apply(stop, stopped, now_ns=T0 + 160_000_000, dt=0)
        self.assertEqual(stopped.presence["presence:jawOpen"], 0.0)
        self.assertIs(stopped.presence["presence:talking"], False)

        text = (HERE / "stage.usda").read_text()
        self.assertIn("custom float presence:gestureTheta = 0", text)
        self.assertIn("custom float presence:gestureYaw = 0", text)

    def test_ao3_4_gesture_does_not_place_the_look_at(self):
        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        plain = json.loads(pstg(aim=aim, gesture_theta=0.0, sampled_ns=now))
        turned = json.loads(pstg(aim=aim, gesture_theta=1.57, gesture_yaw=-0.4, sampled_ns=now))
        self.assertEqual(snapshot.look_target(plain), snapshot.look_target(turned))
        self.assertEqual(snapshot.look_target(plain), snapshot.plane_point(0.1, 0.1, ASPECT))

        left = snapshot.Plane()
        right = snapshot.Plane()
        left_box = snapshot.Mailbox()
        right_box = snapshot.Mailbox()
        left_box.offer(pstg(aim=aim, gesture_theta=0.0, sampled_ns=now))
        right_box.offer(pstg(aim=aim, gesture_theta=1.57, gesture_yaw=-0.4, sampled_ns=now))
        snapshot.apply(left_box, left, now_ns=now, dt=1.0 / 60.0)
        snapshot.apply(right_box, right, now_ns=now, dt=1.0 / 60.0)
        self.assertEqual(left.look_at, right.look_at)
        self.assertEqual(right.presence["presence:gestureTheta"], 1.57)
        self.assertEqual(right.presence["presence:gestureYaw"], -0.4)
        self.assertIsNone(right_box.peek()[1])
        self.assertEqual(right.presence["presence:jawOpen"], 0.0)

    def test_ao3_5_disconnect_and_stale_clear_the_mouth(self):
        now = T0
        open_face = pstf(
            cues=[{"start": 0.0, "end": 1.0, "jaw": 0.85, "shape": "D"}],
            duration=1.0,
            ended=False,
            origin=now - 200_000_000,
        )

        stage = snapshot.Plane()
        box = snapshot.Mailbox()
        box.offer(pstg(talking=True, sampled_ns=now))
        box.offer(open_face)
        snapshot.apply(box, stage, now_ns=now, dt=0)
        self.assertAlmostEqual(stage.presence["presence:jawOpen"], 0.85, places=6)
        self.assertIs(stage.presence["presence:talking"], True)
        box.mark_disconnected()
        snapshot.apply(box, stage, now_ns=now, dt=0)
        self.assertEqual(stage.presence["presence:jawOpen"], 0.0)
        self.assertIs(stage.presence["presence:talking"], False)
        self.assertFalse(box.peek()[1]["ended"])

        stale = snapshot.Plane()
        fresh = snapshot.Mailbox()
        fresh.offer(pstg(talking=True, sampled_ns=now))
        fresh.offer(open_face)
        snapshot.apply(fresh, stale, now_ns=now, dt=0)
        self.assertAlmostEqual(stale.presence["presence:jawOpen"], 0.85, places=6)
        old = snapshot.Mailbox()
        old.offer(pstg(talking=True, sampled_ns=now - 8000 * 1_000_000 - 1))
        old.offer(open_face)
        snapshot.apply(old, stale, now_ns=now, dt=0)
        self.assertEqual(stale.presence["presence:jawOpen"], 0.0)
        self.assertIs(stale.presence["presence:talking"], False)
        self.assertFalse(old.peek()[1]["ended"])

        hidden_stage = snapshot.Plane()
        shown = snapshot.Mailbox()
        shown.offer(pstg(talking=True, sampled_ns=now))
        shown.offer(open_face)
        snapshot.apply(shown, hidden_stage, now_ns=now, dt=0)
        tomb = snapshot.Mailbox()
        tomb.offer(pstg(hidden=True, talking=True, sampled_ns=now))
        snapshot.apply(tomb, hidden_stage, now_ns=now, dt=0)
        self.assertEqual(hidden_stage.presence["presence:jawOpen"], 0.0)
        self.assertIs(hidden_stage.presence["presence:talking"], False)
        self.assertIsNone(tomb.peek()[1])


ACE_ENV = (
    "PRESENCE_ACE_USD",
    "PRESENCE_ACE_SKEL",
    "PRESENCE_ACE_VAR_TALKING",
    "PRESENCE_ACE_VAR_JAW",
)
SKEL = "/World/Avatar/SkelRoot"


class GraphCharacter:
    """Stand-in for an Omniverse animation-graph character. No ``omni`` import."""

    def __init__(self):
        self.handle = self
        self.calls = []
        self.paths = []

    def get(self, path):
        self.paths.append(path)
        return self.handle

    def set_variable(self, name, value):
        self.calls.append((name, value))


class Ao5Avatar(unittest.TestCase):
    def setUp(self):
        snapshot._missing_usd_path = None
        snapshot._missing_character_path = None
        snapshot._failed_set_variable_path = None

    def test_ao5_1_unset_usd_leaves_avatar_empty_and_look_at_follows(self):
        text = (HERE / "stage.usda").read_text()
        self.assertIn("/World/Avatar", usda_prim_paths(text))
        self.assertNotIn("@", text)
        self.assertNotIn("payload =", text)
        readme = (HERE / "README.md").read_text()
        self.assertIn("| Peer writes | A graph reads it by |", readme)
        self.assertIn("The peer does not prepend `graph:variable:`.", readme)

        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(aim=aim, talking=False, sampled_ns=now))
        target = snapshot.plane_point(0.1, 0.1, ASPECT)
        snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env={})
        self.assertEqual(stage.avatar_payloads, [])
        moved = _dist(stage.look_at)
        self.assertGreater(moved, 0.0)
        self.assertLess(moved, _dist(target))
        _settle(box, stage, now)
        self.assertAlmostEqual(stage.look_at[0], target[0], places=6)
        self.assertAlmostEqual(stage.look_at[1], target[1], places=6)
        self.assertEqual(stage.seat, (0.0, 0.0))
        self.assertEqual(stage.avatar_payloads, [])
        for blank in ("", "   "):
            snapshot.apply(box, stage, now_ns=now, dt=0, env={"PRESENCE_ACE_USD": blank})
            self.assertEqual(stage.avatar_payloads, [])
            self.assertAlmostEqual(stage.look_at[0], target[0], places=6)

    def test_ao5_2_missing_usd_logs_once(self):
        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        with tempfile.TemporaryDirectory(prefix="ace-missing-") as directory:
            path = str(Path(directory) / "avatar.usda")
            env = {"PRESENCE_ACE_USD": path}
            line = f"[stage] PRESENCE_ACE_USD {path} is not a file"
            box = snapshot.Mailbox()
            stage = snapshot.Plane()
            box.offer(pstg(aim=aim, sampled_ns=now))
            err = StringIO()
            with redirect_stderr(err):
                snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env)
                snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env)
            self.assertEqual(err.getvalue().count(line), 1)
            self.assertEqual(stage.avatar_payloads, [])
            self.assertGreater(_dist(stage.look_at), 0.0)

            Path(path).write_text("#usda 1.0\n")
            snapshot.apply(box, stage, now_ns=now, dt=0, env=env)
            self.assertEqual(stage.avatar_payloads, [path])

            os.remove(path)
            again = StringIO()
            with redirect_stderr(again):
                snapshot.apply(box, stage, now_ns=now, dt=0, env=env)
            self.assertEqual(again.getvalue().count(line), 1)
            self.assertEqual(stage.avatar_payloads, [])

    def test_ao5_3_existing_usda_is_the_payload_string(self):
        self.assertNotIn("pxr", sys.modules)
        token = "ao5-payload-token-not-inlined"
        path = None
        try:
            handle = tempfile.NamedTemporaryFile(
                prefix="ace-avatar-", suffix=".usda", delete=False, mode="w"
            )
            path = handle.name
            handle.write(f"#usda 1.0\n# {token}\n")
            handle.close()
            now = T0
            box = snapshot.Mailbox()
            stage = snapshot.Plane()
            box.offer(pstg(sampled_ns=now))
            env = {"PRESENCE_ACE_USD": path}
            snapshot.apply(box, stage, now_ns=now, env=env)
            self.assertEqual(stage.avatar_payloads, [path])
            self.assertNotIn(token, stage.avatar_payloads[0])
            snapshot.apply(box, stage, now_ns=now, env=env)
            self.assertEqual(stage.avatar_payloads, [path])
        finally:
            if path is not None:
                os.unlink(path)
        self.assertNotIn("pxr", sys.modules)
        self.assertFalse(any(name == "omni" or name.startswith("omni.") for name in sys.modules))

    def test_ao5_4_set_variable_uses_the_operator_names(self):
        character = GraphCharacter()
        env = {
            "PRESENCE_ACE_SKEL": SKEL,
            "PRESENCE_ACE_VAR_TALKING": "isTalking",
            "PRESENCE_ACE_VAR_JAW": "jawOpen",
        }
        now = T0 + 160_000_000
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(talking=True, sampled_ns=T0))
        box.offer(_face_at(0.16, list(FADE_CUES), duration=0.5))
        snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env, get_character=character.get)
        self.assertEqual([name for name, _value in character.calls], ["isTalking", "jawOpen"])
        self.assertIs(character.calls[0][1], True)
        self.assertAlmostEqual(character.calls[1][1], 0.85, places=6)
        self.assertEqual(character.paths, [SKEL])

        jaw_only = GraphCharacter()
        jaw_env = {
            "PRESENCE_ACE_SKEL": SKEL,
            "PRESENCE_ACE_VAR_TALKING": "",
            "PRESENCE_ACE_VAR_JAW": "jawOpen",
        }
        snapshot.apply(box, stage, now_ns=now, dt=0, env=jaw_env, get_character=jaw_only.get)
        self.assertEqual([name for name, _value in jaw_only.calls], ["jawOpen"])

    def test_ao5_4_empty_skel_still_moves_the_prims(self):
        seen = []

        def getter(path):
            seen.append(path)
            raise AssertionError(path)

        env = {
            "PRESENCE_ACE_SKEL": "",
            "PRESENCE_ACE_VAR_TALKING": "isTalking",
            "PRESENCE_ACE_VAR_JAW": "jawOpen",
        }
        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(aim=aim, seat_uv=(0.0, 0.0), talking=True, sampled_ns=now))
        snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env, get_character=getter)
        self.assertEqual(seen, [])
        self.assertGreater(_dist(stage.look_at), 0.0)
        self.assertGreater(_dist(stage.seat), 0.0)
        self.assertEqual(stage.avatar_payloads, [])

    def test_ao5_4_missing_character_logs_once(self):
        character = GraphCharacter()
        character.handle = None
        env = {
            "PRESENCE_ACE_SKEL": SKEL,
            "PRESENCE_ACE_VAR_TALKING": "isTalking",
            "PRESENCE_ACE_VAR_JAW": "jawOpen",
        }
        other = "/World/Avatar/Other"
        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(aim=aim, talking=True, sampled_ns=now))
        line = f"[stage] no animation-graph character at {SKEL}"
        err = StringIO()
        with redirect_stderr(err):
            snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env, get_character=character.get)
            snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env, get_character=character.get)
        self.assertEqual(err.getvalue().count(line), 1)
        self.assertEqual(character.calls, [])
        self.assertEqual(character.paths, [SKEL, SKEL])
        self.assertGreater(_dist(stage.look_at), 0.0)

        other_line = f"[stage] no animation-graph character at {other}"
        changed = StringIO()
        with redirect_stderr(changed):
            snapshot.apply(
                box,
                stage,
                now_ns=now,
                dt=0,
                env={**env, "PRESENCE_ACE_SKEL": other},
                get_character=character.get,
            )
        self.assertEqual(changed.getvalue().count(other_line), 1)

        character.handle = character
        found = StringIO()
        with redirect_stderr(found):
            snapshot.apply(box, stage, now_ns=now, dt=0, env=env, get_character=character.get)
        self.assertEqual(found.getvalue(), "")
        self.assertEqual([name for name, _value in character.calls], ["isTalking", "jawOpen"])

        character.handle = None
        character.calls.clear()
        lost = StringIO()
        with redirect_stderr(lost):
            snapshot.apply(box, stage, now_ns=now, dt=0, env=env, get_character=character.get)
        self.assertEqual(lost.getvalue().count(line), 1)
        self.assertEqual(character.calls, [])

    def test_ao5_4_plane_does_not_import_the_graph(self):
        env = {
            "PRESENCE_ACE_SKEL": SKEL,
            "PRESENCE_ACE_VAR_TALKING": "isTalking",
            "PRESENCE_ACE_VAR_JAW": "jawOpen",
        }
        now = T0
        aim = {"id": "a", "u": 0.0, "v": 0.0, "w": 0.2, "h": 0.2}
        box = snapshot.Mailbox()
        stage = snapshot.Plane()
        box.offer(pstg(aim=aim, sampled_ns=now))
        err = StringIO()
        with redirect_stderr(err):
            snapshot.apply(box, stage, now_ns=now, dt=1.0 / 60.0, env=env)
        self.assertEqual(err.getvalue(), "")
        self.assertGreater(_dist(stage.look_at), 0.0)
        self.assertNotIn("pxr", sys.modules)
        self.assertNotIn("omni.anim.graph.core", sys.modules)

    def test_ao5_5_daemon_does_not_read_the_ace_env(self):
        source = (HERE / "snapshot.py").read_text()
        for needle in ACE_ENV:
            self.assertIn(needle, source)
        self.assertNotIn("graph:variable:", source)
        self.assertNotIn("AnimationDataService", source)
        self.assertNotIn("mouthClose", source)
        hits = []
        root = REPO / "daemon"
        for path in root.rglob("*"):
            if not path.is_file() or "target" in path.parts:
                continue
            if path.suffix not in {".rs", ".toml", ".md", ".json", ".txt", ".lock"}:
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            for needle in ACE_ENV:
                if needle in text:
                    hits.append(f"{path.relative_to(REPO)}: {needle}")
        self.assertEqual(hits, [])


if __name__ == "__main__":
    unittest.main()
