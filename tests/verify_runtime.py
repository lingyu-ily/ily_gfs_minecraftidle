"""Run against a disposable Calagopus database loaded with fixtures.sql."""

from collections import defaultdict
from contextlib import ExitStack, contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from socketserver import StreamRequestHandler, ThreadingTCPServer
from threading import Lock, Thread
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen
import json
import os
import re
import struct
import subprocess
import sys
import time


BASE = "http://127.0.0.1:18000"
EXTENSION = "/extensions/ily.gfs.minecraftidle/settings"
ADMIN = "/api/admin" + EXTENSION
PASSWORD = Path("/tmp/idle-test-password").read_text()
EGGS = [f"20000000-0000-4000-8000-00000000000{number}" for number in (1, 2)]


def server(case):
    return f"/api/client/servers/30000000-0000-4000-8000-00000000000{case}" + EXTENSION


def api(path, *, cookie=None, payload=None, method=None, expected=200):
    headers = {"Accept": "application/json", "Content-Type": "application/json"}
    if cookie:
        headers["Cookie"] = cookie
    data = None if payload is None else json.dumps(payload).encode()
    req = Request(BASE + path, data=data, headers=headers, method=method)
    try:
        response = urlopen(req, timeout=10)
    except HTTPError as error:
        response = error
    with response:
        raw = response.read()
        assert response.status == expected, (path, response.status, raw[:400])
        return (json.loads(raw) if raw else None), response.headers


def login(username):
    body, headers = api("/api/auth/login", payload={"user": username, "password": PASSWORD})
    assert body["type"] == "completed", body.get("type")
    return headers["Set-Cookie"].split(";", 1)[0]


def until(predicate, timeout_seconds, message):
    deadline = time.monotonic() + timeout_seconds
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.25)
    assert predicate(), message


@contextmanager
def panel(primary):
    env = dict(os.environ, BIND="127.0.0.1", PORT="18000", APP_PRIMARY=str(primary).lower(), DATABASE_MIGRATE="true")
    with open("/tmp/idle-runtime-panel.log", "ab", buffering=0) as log:
        process = subprocess.Popen([sys.argv[1]], env=env, stdout=log, stderr=log)
        try:
            def ready():
                assert process.poll() is None, "Calagopus exited. See /tmp/idle-runtime-panel.log."
                try:
                    api("/api/settings")
                    return True
                except URLError:
                    return False

            until(ready, 25, "Calagopus did not start")
            yield
        finally:
            process.terminate()
            try:
                process.wait(timeout=12)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)


def pack(value):
    """Encode the small set of MessagePack values returned by the Wings fixture."""
    if isinstance(value, dict):
        return bytes([0x80 | len(value)]) + b"".join(pack(key) + pack(item) for key, item in value.items())
    if isinstance(value, str):
        raw = value.encode()
        return bytes([0xA0 | len(raw)]) + raw
    if isinstance(value, float):
        return b"\xCB" + struct.pack(">d", value)
    return b"\xCF" + struct.pack(">Q", value)


class Probes:
    def __init__(self):
        self.lock = Lock()
        self.reset()

    def reset(self):
        with self.lock:
            self.samples = defaultdict(list)
            self.stops = defaultdict(list)
            self.recheck_with_players = 0
            self.start = time.monotonic()

    def counts(self, case):
        with self.lock:
            return len(self.samples[case]), len(self.stops[case])


probes = Probes()
WINGS_PATH = re.compile(r"/api/servers/30000000-0000-4000-8000-00000000000([1-9])/(utilization|power)")


class Wings(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send_payload(self, code, data):
        body = pack(data)
        self.send_response(code)
        self.send_header("Content-Type", "application/msgpack")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        route = WINGS_PATH.fullmatch(self.path)
        if not route or route[2] != "utilization":
            return self.send_payload(404, {"error": "fixture route not found"})
        case = int(route[1])
        with probes.lock:
            elapsed = time.monotonic() - probes.start
            uptime = int((300 + elapsed) * 1000)
            if case == 5 and len(probes.samples[case]) >= 2:
                uptime = int((5 + max(0, elapsed - 30)) * 1000)
        usage = dict(memory_bytes=1, memory_limit_bytes=1, disk_bytes=1, state="running",
                     network=dict(rx_bytes=0, rx_packets=0, tx_bytes=0, tx_packets=0),
                     cpu_absolute=0.0, cpu_limit_absolute=100, uptime=uptime)
        self.send_payload(200, {"utilization": usage})

    def do_POST(self):
        route = WINGS_PATH.fullmatch(self.path)
        payload = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        if not route or route[2] != "power" or payload != b"\x82\xa6action\xa4stop\xacwait_seconds\xc0":
            return self.send_payload(400, {"error": "expected graceful stop"})
        with probes.lock:
            probes.stops[int(route[1])].append(time.monotonic())
        self.send_payload(202, {})


class Minecraft(StreamRequestHandler):
    def handle(self):
        self.connection.settimeout(5)
        handshake_length = self.rfile.read(1)
        if not handshake_length:
            return
        self.rfile.read(handshake_length[0])
        assert self.rfile.read(2) == b"\x01\x00"
        case = self.server.server_address[1] - 18560
        with probes.lock:
            now = time.monotonic()
            samples = probes.samples[case]
            closely_spaced = bool(samples) and now - samples[-1] < 6
            samples.append(now)
            index = len(samples)
            online = int((case == 2 and closely_spaced) or (case == 3 and index == 3))
            if case == 2 and online:
                probes.recheck_with_players += 1
        if case == 4 and index == 3:
            time.sleep(4)
            return
        body = json.dumps({"players": {"online": online}}).encode()
        self.wfile.write(bytes([len(body) + 2, 0, len(body)]) + body)


def serve(stack, server):
    stack.callback(server.server_close)
    Thread(target=server.serve_forever, daemon=True).start()
    stack.callback(server.shutdown)


def put(path, cookie, data, expected=200):
    return api(path, method="PUT", cookie=cookie, payload=data, expected=expected)[0]


def verify():
    with ExitStack() as stack:
        serve(stack, ThreadingHTTPServer(("127.0.0.1", 18084), Wings))
        for case in range(1, 10):
            serve(stack, ThreadingTCPServer(("127.0.0.1", 18560 + case), Minecraft))

        with panel(False):
            admin, owner, subuser = (login(user) for user in ("idleadmin", "idleowner", "idlesubuser"))
            default, _ = api(ADMIN, cookie=admin)
            assert default["settings"] == {"idle_minutes": 15, "egg_uuids": []}, default["settings"]
            api(ADMIN, cookie=owner, expected=401)
            put(ADMIN, admin, {"idle_minutes": 0, "egg_uuids": EGGS}, expected=400)
            put(ADMIN, admin, {"idle_minutes": 1, "egg_uuids": EGGS}, expected=200)
            assert api(server(1), cookie=owner)[0] == {"eligible": True, "enabled": True, "idle_minutes": 1}
            assert api(server(9), cookie=owner)[0]["eligible"] is False
            put(server(9), owner, {"enabled": False}, expected=409)
            put(server(1), subuser, {"enabled": False}, expected=403)
            assert put(server(6), subuser, {"enabled": False})["enabled"] is False
            put(ADMIN, admin, {"idle_minutes": 1, "egg_uuids": []})
            put(ADMIN, admin, {"idle_minutes": 1, "egg_uuids": EGGS})
            assert api(server(6), cookie=owner)[0]["enabled"] is False
            print("PASS defaults, admin validation, server permissions and opt-out", flush=True)

        with panel(True):
            until(lambda: probes.counts(8)[0] >= 2, 40, "expected two empty samples before removing Egg 2")
            put(ADMIN, admin, {"idle_minutes": 1, "egg_uuids": EGGS[:1]})
            until(lambda: probes.counts(1)[0] >= 3, 22, "expected post-removal sample of eligible server")
            assert probes.counts(8) == (2, 0), probes.counts(8)
            assert not probes.stops[1], "first panel must not reach its deadline"
            print("PASS removing an Egg cancels its countdown", flush=True)

        probes.reset()
        with panel(True):
            assert api(server(6), cookie=owner)[0]["enabled"] is False
            until(lambda: probes.counts(7)[0] >= 2, 40, "expected empty samples before opt-out")
            put(server(7), owner, {"enabled": False})
            until(lambda: probes.counts(1)[1] == 1, 75, "empty server failed to stop")
            with probes.lock:
                assert probes.stops[1][0] - probes.samples[1][0] >= 59.9, "panel restart did not reset countdown"
            until(lambda: probes.recheck_with_players > 0, 20, "expected someone to join at the confirmation query")
            assert all(probes.counts(case)[1] == 0 for case in range(2, 10)), dict(probes.stops)
            assert probes.counts(6)[0] == probes.counts(8)[0] == probes.counts(9)[0] == 0
            time.sleep(17)
            assert probes.counts(1)[1] == 1, "duplicate stop while Wings still reports running"
            print("PASS normal Stop, final recheck, join, timeout, Wings restart, opt-out and panel restart", flush=True)


if __name__ == "__main__":
    verify()
