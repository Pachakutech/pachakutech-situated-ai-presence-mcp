"""AO2. System Python. This file does not import pxr."""

import json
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


def pstg(seq=1, values=None, hidden=False, sampled_ns=None, ttl_ms=8000, marks=None, cols=2, rows=2):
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
        "seat": {"x": 850, "y": 430, "edge": 220, "u": 0.5, "v": 0.5},
        "aim": None,
        "talking": False,
        "gestureTheta": 0.0,
        "gestureYaw": 0.0,
        "presenceId": None,
    }
    return json.dumps(body).encode()


def pstf(clip=7):
    body = {
        "magic": "PSTF",
        "version": 1,
        "seq": 1,
        "clip": clip,
        "ended": False,
        "playheadOriginNs": 1,
        "latencyNs": 0,
        "durationS": 0.5,
        "fadeS": 0.06,
        "cues": [{"start": 0.0, "end": 0.5, "jaw": 0.85, "shape": "a"}],
    }
    return json.dumps(body).encode()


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


if __name__ == "__main__":
    unittest.main()
