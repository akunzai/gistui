#!/usr/bin/env python3
"""Loopback stand-in for gist.githubusercontent.com, for the gistui demo.

gistui reads a gist file's text from its `raw_url` over HTTP, not through `gh`
(#584), so the fake `gh` points every `raw_url` here. Serves the exact bytes of a
file from the JSON store at $GISTUI_DEMO_HOME/state/gists.json, read per request
so edits made through the fake `gh` show up.

URL shape, as on GitHub: /<user>/<gist_id>/raw/<blob_sha>/<filename>, where
<blob_sha> is the file's git blob sha. It is resolved against the current files
and every seeded revision, so historical versions work too.

Binds 127.0.0.1 on an OS-assigned port and writes it to state/raw-port. Exits
when that file's directory disappears, so a killed recording leaves no orphan.
"""
import hashlib
import http.server
import json
import os
import pathlib
import threading
import time
import urllib.parse

HOME = pathlib.Path(os.environ["GISTUI_DEMO_HOME"])
STATE_DIR = HOME / "state"
STORE = STATE_DIR / "gists.json"
PORT_FILE = STATE_DIR / "raw-port"


def blob_sha(content):
    data = content.encode()
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def find(gid, sha, filename):
    gist = json.loads(STORE.read_text()).get("gists", {}).get(gid)
    if gist is None:
        return None
    snapshots = [gist.get("files", {})]
    snapshots += [c["files"] for c in gist.get("commits") or [] if "files" in c]
    for files in snapshots:
        content = files.get(filename)
        if content is not None and blob_sha(content) == sha:
            return content.encode()
    return None


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        parts = [urllib.parse.unquote(p) for p in self.path.split("?", 1)[0].split("/")]
        # ['', user, gist_id, 'raw', sha, filename]
        body = None
        if len(parts) == 6 and parts[3] == "raw":
            try:
                body = find(parts[2], parts[4], parts[5])
            except (OSError, ValueError):
                body = None
        if body is None:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def watch_state_dir():
    while STATE_DIR.is_dir():
        time.sleep(1)
    os._exit(0)


def main():
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    tmp = PORT_FILE.with_suffix(".tmp")
    tmp.write_text(str(server.server_address[1]))
    tmp.replace(PORT_FILE)
    threading.Thread(target=watch_state_dir, daemon=True).start()
    server.serve_forever()


if __name__ == "__main__":
    main()
