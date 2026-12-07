#!/usr/bin/env python3
"""Serve web/ with the headers that make the page cross-origin isolated
(COOP/COEP), which the threaded build (web/pkg-mt) needs for
SharedArrayBuffer.  Without them the page uses the single-threaded build.

usage: python3 scripts/serve-web.py [PORT]   (default 8000)
"""
import functools
import http.server
import os
import sys


class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".wasm": "application/wasm", ".js": "text/javascript"}

    def end_headers(self):
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()


port = int(sys.argv[1]) if len(sys.argv) > 1 else 8000
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "web")
server = http.server.ThreadingHTTPServer(("", port), functools.partial(Handler, directory=root))
print(f"serving {os.path.normpath(root)} on http://localhost:{port}/ (cross-origin isolated)")
server.serve_forever()
