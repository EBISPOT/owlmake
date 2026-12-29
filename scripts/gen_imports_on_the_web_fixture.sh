#!/usr/bin/env bash
# Record what ROBOT makes of an ontology whose import no catalog maps and only the web has,
# under tests/fixtures/imports-on-the-web: the property the import declares is what the
# cardinalities of the ontology are on, and its unnamed individual is numbered ahead of theirs.
#
#   scripts/gen_imports_on_the_web_fixture.sh
#
# Needs Docker: ROBOT 1.9.11 (odkfull v1.7) finds the import behind a proxy that answers for
# ontology.invalid with the files of the fixture.
set -euo pipefail
dir="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/imports-on-the-web"
docker run --rm -i --network none -v "$dir":/work -w /work obolibrary/odkfull:v1.7 bash -s "$(id -u):$(id -g)" <<'INSIDE'
set -euo pipefail
cat > /tmp/proxy.py <<'P'
import http.server, os
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = "/work/" + self.path.rsplit("/", 1)[1]
        found = self.path.startswith("http://ontology.invalid/") and os.path.isfile(path)
        body = open(path, "rb").read() if found else b""
        self.send_response(200 if found else 404); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", 8000), H).serve_forever()
P
python3 /tmp/proxy.py & sleep 1
export JAVA_OPTS="-Dhttp.proxyHost=127.0.0.1 -Dhttp.proxyPort=8000"
robot convert -i in.owl -f ofn -o converted.robot.ofn
robot merge -i in.owl -o merged.robot.ofn
robot remove -i in.owl --select imports --trim false convert -f ofn -o alone.robot.ofn
chown "$1" ./*.robot.ofn
INSIDE
