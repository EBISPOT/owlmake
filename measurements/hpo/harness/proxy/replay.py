"""mitmproxy addon: every GET is fetched once and answered with the same bytes from then on."""
import hashlib, json, os, subprocess, threading, time
from mitmproxy import http
from mitmproxy.script import concurrent
CACHE = os.environ["REPLAY_CACHE"]
LOG = os.environ["REPLAY_LOG"]
LIVE = os.environ.get("REPLAY_LIVE") == "1"
locks, guard = {}, threading.Lock()
DROP = {"transfer-encoding", "content-encoding", "content-length", "connection", "keep-alive", "strict-transport-security", "alt-svc"}

def fetch(url, key):
    b, h = f"{CACHE}/{key}.body.part", f"{CACHE}/{key}.hdr"
    real = "https://" + url[7:] if url.startswith("http://") else url
    real = real.replace("https://repo.maven.apache.org/maven2/", "https://maven-central.storage-download.googleapis.com/maven2/")
    for attempt in range(4):
        r = subprocess.run(["curl", "-sS", "--compressed", "--max-time", "1500", "-H", "User-Agent: curl/7.81.0", "-H", "Accept: */*",
                            "-D", h, "-o", b, real], capture_output=True, text=True)
        if r.returncode == 0:
            break
        time.sleep(3 * (attempt + 1))
    else:
        return None
    blocks = [x for x in open(h, errors="replace").read().replace("\r", "").split("\n\n") if x.startswith("HTTP/")]
    last = blocks[-1].split("\n")
    status = int(last[0].split()[1])
    headers = [l.split(": ", 1) for l in last[1:] if ": " in l]
    headers = [[k, v] for k, v in headers if k.lower() not in DROP]
    if not os.path.exists(b):
        open(b, "wb").close()
    os.rename(b, f"{CACHE}/{key}.body")
    os.unlink(h)
    if status in (401, 403, 407, 429, 500, 502, 503, 504):
        return None
    json.dump({"url": url, "status": status, "headers": headers}, open(f"{CACHE}/{key}.json", "w"))
    return True

@concurrent
def request(flow: http.HTTPFlow):
    url = flow.request.pretty_url
    who = flow.client_conn.peername[0]
    if flow.request.method not in ("GET", "HEAD") or "info/refs" in url:
        open(LOG, "a").write(f"{time.time():.0f} {who} PASS {flow.request.method} {url}\n")
        return
    key = hashlib.sha256(url.encode()).hexdigest()[:24]
    with guard:
        lock = locks.setdefault(key, threading.Lock())
    with lock:
        hit = os.path.exists(f"{CACHE}/{key}.json")
        if not hit and not fetch(url, key):
            open(LOG, "a").write(f"{time.time():.0f} {who} FAIL GET {url}\n")
            flow.response = http.Response.make(502, b"replay: fetch failed\n")
            return
    m = json.load(open(f"{CACHE}/{key}.json"))
    body = b"" if flow.request.method == "HEAD" else open(f"{CACHE}/{key}.body", "rb").read()
    open(LOG, "a").write(f"{time.time():.0f} {who} {'HIT' if hit else 'NEW'} {flow.request.method} {m['status']} {len(body)} {url}\n")
    flow.response = http.Response.make(m["status"], body, [(k.encode(), v.encode()) for k, v in m["headers"]])
