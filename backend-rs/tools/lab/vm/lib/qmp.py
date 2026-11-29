#!/usr/bin/env python3
"""Minimal QMP client for the lab (stdlib only).

Usage:
  qmp.py <unix-socket> status
  qmp.py <unix-socket> powerdown
  qmp.py <unix-socket> quit
  qmp.py <unix-socket> <qmp-command> [json-arguments]

Prints one JSON object and exits 0 unless QMP returned an error.
"""

from __future__ import annotations

import json
import socket
import sys
import time


def connect(path: str, deadline: float = 5.0) -> socket.socket:
    last_error: OSError | None = None
    end = time.time() + deadline
    while time.time() < end:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(5.0)
        try:
            sock.connect(path)
            return sock
        except OSError as error:  # noqa: PERF203 - retry until the deadline
            last_error = error
            sock.close()
            time.sleep(0.1)
    raise SystemExit(f"cannot connect to QMP socket {path}: {last_error}")


def read_message(handle) -> dict | None:
    while True:
        line = handle.readline()
        if not line:
            return None
        message = json.loads(line)
        if "event" in message:
            continue
        return message


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    path, command = argv[1], argv[2]
    arguments = json.loads(argv[3]) if len(argv) > 3 else None

    sock = connect(path)
    handle = sock.makefile("rwb")
    greeting = read_message(handle)
    if greeting is None:
        raise SystemExit("QMP closed before the greeting")

    def send(payload: dict) -> dict | None:
        handle.write((json.dumps(payload) + "\n").encode("utf-8"))
        handle.flush()
        return read_message(handle)

    send({"execute": "qmp_capabilities"})
    request: dict = {"execute": command}
    if arguments is not None:
        request["arguments"] = arguments
    response = send(request)
    sock.close()
    if response is None:
        print(json.dumps({"error": "QMP closed without a response"}))
        return 1
    print(json.dumps(response, sort_keys=True))
    return 0 if "error" not in response else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
