#!/usr/bin/env python3
"""Exercise the image health command against a real local Velora + disposable SQLite.

Run with: python3 tests/docker_health_live.py /path/to/velora-server
This does not need Docker, SMTP, Telegram or external network access.
"""
import http.client
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time


def request(port, path, host="unlisted.invalid"):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        connection.request("GET", path, headers={"Host": host})
        response = connection.getresponse()
        return response.status, response.read(), response.getheader("Location")
    finally:
        connection.close()


def main(binary):
    with tempfile.TemporaryDirectory(prefix="velora-health-") as directory:
        path = str(Path(directory) / "fixture.sqlite3")
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        assert port != 8080
        env = {
            "PATH": os.environ["PATH"],
            "APP_ENV": "development",
            "APP_BIND": f"0.0.0.0:{port}",
            "SQLITE_PATH": path,
            "ALLOWED_HOSTS": "bank.invalid,land.invalid,pay.invalid",
            "BANK_HOST": "bank.invalid",
            "LANDING_HOST": "land.invalid",
            "PAY_HOST": "pay.invalid",
            "VELORA_LOG_HTTP": "false",
        }
        subprocess.run([binary, "--init"], env=env, check=True, timeout=30)
        with subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL) as server:
            try:
                until = time.monotonic() + 15
                while time.monotonic() < until:
                    assert server.poll() is None, "fixture server exited early"
                    try:
                        if request(port, "/healthz")[0] == 200:
                            break
                    except OSError:
                        pass
                    time.sleep(.05)
                else:
                    raise RuntimeError("fixture did not become ready")
                assert request(port, "/healthz") == (200, b"", None)
                assert request(port, "/healthz", "pay.invalid") == (200, b"", None)
                assert request(port, "/")[0] == 421
                assert request(port, "/pay/test")[0] == 421

                # The image command must work without any configured public
                # hosts, TLS settings or database path in its own environment.
                probe_env = {"PATH": env["PATH"], "APP_BIND": env["APP_BIND"]}
                def probe(expected):
                    got = subprocess.run([binary, "--healthcheck"], env=probe_env,
                                         capture_output=True, timeout=5)
                    assert (got.returncode, got.stdout, got.stderr) == (expected, b"", b""), got

                probe(0)
                # Isolated DB only: temporarily remove the readiness marker.
                # SELECT 1 would incorrectly indicate readiness in this case.
                with sqlite3.connect(path, timeout=5) as db:
                    db.execute("DROP TABLE writer_gate")
                assert request(port, "/healthz") == (503, b"", None)
                probe(1)
            finally:
                server.terminate()
                server.wait(timeout=10)
        probe(1)
    print("Docker health command: custom internal port, split domains, SQLite failure and stopped listener passed")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))
