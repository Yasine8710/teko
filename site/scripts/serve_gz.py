# Local static server for dist/ with gzip and long caching, so Lighthouse sees what a real host serves.
# Usage: python scripts/serve_gz.py [port]
import gzip, http.server, io, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent / "dist"
TEXT = (".html", ".css", ".js", ".svg", ".json", ".xml", ".txt")


class H(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k):
        super().__init__(*a, directory=str(ROOT), **k)

    def log_message(self, *a):
        pass

    def send_head(self):
        path = Path(self.translate_path(self.path))
        if path.is_dir():
            path = path / "index.html"
        if path.suffix not in TEXT or "gzip" not in self.headers.get("Accept-Encoding", "") or not path.is_file():
            return super().send_head()
        body = gzip.compress(path.read_bytes())
        self.send_response(200)
        self.send_header("Content-Type", self.guess_type(str(path)))
        self.send_header("Content-Encoding", "gzip")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-cache" if path.suffix == ".html" else "public, max-age=31536000, immutable")
        self.end_headers()
        return io.BytesIO(body)


http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 4323), H).serve_forever()
