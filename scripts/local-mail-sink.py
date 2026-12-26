#!/usr/bin/env python3
"""Local Maildev replacement for the payment-gateway test deployment.

SMTP on 127.0.0.1:1025, web inbox on http://127.0.0.1:1080. It stores messages in
memory only, so it is safe for a development/test box. No authentication, no relay:
it accepts a message from loopback and keeps it for inspection.

Why not Maildev itself? The local deployment must work with the Python standard
library alone; this script is the zero-dependency equivalent the UAT Studio and the
merchant sign-in maintenance gate expect.

Usage:
    python3 scripts/local-mail-sink.py [--smtp-port 1025] [--http-port 1080]
"""

from __future__ import annotations

import argparse
import email
import html
import json
import socketserver
import threading
from datetime import datetime, timezone
from email import policy
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MESSAGES: list[dict] = []
LOCK = threading.Lock()
NEXT_ID = 1


def _coerce_text(value: object) -> str:
    if isinstance(value, str):
        return value
    if isinstance(value, (bytes, bytearray)):
        return value.decode("utf-8", "replace")
    return str(value)


def _extract_part_text(part: email.message.Message, fallback: bytes = b"") -> str:
    try:
        content = part.get_content()
    except Exception:
        payload = part.get_payload(decode=True)
        if isinstance(payload, (bytes, bytearray)):
            return payload.decode("utf-8", "replace")
        return fallback.decode("utf-8", "replace")
    return _coerce_text(content)


def _record(raw: bytes) -> None:
    global NEXT_ID
    parsed = email.message_from_bytes(raw, policy=policy.default)
    body = ""
    if parsed.is_multipart():
        for part in parsed.walk():
            if part.get_content_type() == "text/plain":
                body = _extract_part_text(part)
                break
            if part.get_content_type() == "text/html" and not body:
                body = _extract_part_text(part)
    else:
        body = _extract_part_text(parsed, fallback=raw)
    with LOCK:
        MESSAGES.append(
            {
                "id": NEXT_ID,
                "time": datetime.now(timezone.utc).isoformat(),
                "from": str(parsed.get("From", "")),
                "to": str(parsed.get("To", "")),
                "subject": str(parsed.get("Subject", "")),
                "text": body,
            }
        )
        NEXT_ID += 1


class SMTPHandler(socketserver.StreamRequestHandler):
    def _send(self, line: str) -> None:
        self.wfile.write((line + "\r\n").encode())
        self.wfile.flush()

    def handle(self) -> None:
        self._send("220 local-mail-sink ESMTP ready")
        data_mode = False
        buffer = bytearray()
        while True:
            line = self.rfile.readline()
            if not line:
                return
            if data_mode:
                if line in (b".\r\n", b".\n"):
                    _record(bytes(buffer))
                    buffer.clear()
                    data_mode = False
                    self._send("250 2.0.0 queued")
                else:
                    if line.startswith(b".."):
                        line = line[1:]
                    buffer.extend(line)
                continue
            command = line.decode("utf-8", "replace").strip()
            verb = command.split(" ", 1)[0].upper()
            if verb in ("EHLO", "HELO"):
                self._send("250-local-mail-sink")
                self._send("250-8BITMIME")
                self._send("250 SIZE 52428800")
            elif verb == "MAIL":
                self._send("250 2.1.0 sender ok")
            elif verb == "RCPT":
                self._send("250 2.1.5 recipient ok")
            elif verb == "DATA":
                self._send("354 end data with <CR><LF>.<CR><LF>")
                data_mode = True
            elif verb == "RSET":
                buffer.clear()
                data_mode = False
                self._send("250 2.0.0 reset")
            elif verb == "NOOP":
                self._send("250 2.0.0 ok")
            elif verb == "QUIT":
                self._send("221 2.0.0 bye")
                return
            else:
                self._send("502 5.5.2 command not implemented")


class ThreadingSMTPServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


class InboxHandler(BaseHTTPRequestHandler):
    server_version = "local-mail-sink/1.0"

    def log_message(self, fmt: str, *args) -> None:
        return

    def _html(self) -> str:
        with LOCK:
            rows = list(MESSAGES)
        items = []
        for message in reversed(rows):
            items.append(
                "<article>"
                f"<h2>{html.escape(message['subject'] or '(no subject)')}</h2>"
                f"<p><b>From:</b> {html.escape(message['from'])}<br>"
                f"<b>To:</b> {html.escape(message['to'])}<br>"
                f"<b>Time:</b> {html.escape(message['time'])}</p>"
                f"<pre>{html.escape(message['text'])}</pre>"
                "</article>"
            )
        body = "\n".join(items) or "<p>No messages yet.</p>"
        return f"""<!doctype html><html><head><meta charset="utf-8">
<title>Local mail sink</title>
<style>body{{font-family:system-ui,sans-serif;margin:2rem;max-width:60rem}}
article{{border:1px solid #ccc;border-radius:8px;padding:1rem;margin:1rem 0}}
pre{{white-space:pre-wrap;background:#f7f7f7;padding:1rem;border-radius:6px}}</style>
</head><body><h1>Local mail sink</h1>
<p>SMTP inbox for the payment-gateway test deployment. Messages are in memory only.</p>
{body}</body></html>"""

    def do_GET(self) -> None:
        if self.path in ("/", "/index.html"):
            payload = self._html().encode()
            self.send_response(HTTPStatus.OK)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        if self.path.rstrip("/") == "/health":
            payload = b'{"status":"ok"}'
            self.send_response(HTTPStatus.OK)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        if self.path.rstrip("/") in ("/email", "/messages"):
            with LOCK:
                payload = json.dumps(MESSAGES).encode()
            self.send_response(HTTPStatus.OK)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        self.send_error(HTTPStatus.NOT_FOUND)

    def do_DELETE(self) -> None:
        if self.path.rstrip("/") in ("/email", "/messages"):
            with LOCK:
                MESSAGES.clear()
            self.send_response(HTTPStatus.NO_CONTENT)
            self.end_headers()
            return
        self.send_error(HTTPStatus.NOT_FOUND)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smtp-host", default="127.0.0.1")
    parser.add_argument("--smtp-port", type=int, default=1025)
    parser.add_argument("--http-host", default="127.0.0.1")
    parser.add_argument("--http-port", type=int, default=1080)
    args = parser.parse_args()

    smtp = ThreadingSMTPServer((args.smtp_host, args.smtp_port), SMTPHandler)
    thread = threading.Thread(target=smtp.serve_forever, name="smtp", daemon=True)
    thread.start()
    print(
        f"local-mail-sink: SMTP {args.smtp_host}:{args.smtp_port}, "
        f"web http://{args.http_host}:{args.http_port}",
        flush=True,
    )
    httpd = ThreadingHTTPServer((args.http_host, args.http_port), InboxHandler)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        httpd.shutdown()
        smtp.shutdown()


if __name__ == "__main__":
    main()
