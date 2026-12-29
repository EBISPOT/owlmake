"""Record each GET/HEAD once and give every later caller the same bytes."""
import hashlib, json, os, time
from email.utils import parsedate_to_datetime
from mitmproxy import http
ROOT = os.environ["PROXY_CACHE"]
LOG = open(os.path.join(ROOT, "requests.log"), "a", buffering=1)
def key(m, u): return hashlib.sha256(f"{m} {u}".encode()).hexdigest()
def fetch_cached(m, u):
    p = os.path.join(ROOT, key(m, u))
    if not os.path.exists(p + ".json"): return None
    meta = json.load(open(p + ".json")); body = open(p + ".body", "rb").read()
    return meta, body
class Cache:
    def request(self, f):
        r = f.request
        u = r.pretty_url.replace("http://", "https://", 1) if r.scheme == "http" else r.pretty_url
        f.metadata["url"] = u; f.metadata["asked"] = r.pretty_url
        if r.method in ("GET", "HEAD"):
            hit = fetch_cached(r.method, u)
            if hit:
                meta, body = hit; h = dict(meta["headers"]); low = {k.lower(): v for k, v in h.items()}
                nm = r.headers.get("If-None-Match"); ms = r.headers.get("If-Modified-Since"); not_mod = False
                if meta["status"] == 200:
                    if nm: not_mod = "etag" in low and low["etag"].replace("W/", "") in nm
                    elif ms and "last-modified" in low:
                        try: not_mod = parsedate_to_datetime(low["last-modified"]) <= parsedate_to_datetime(ms)
                        except Exception: pass
                if not_mod:
                    f.response = http.Response.make(304, b"", {k: v for k, v in h.items() if k.lower() in ("etag", "last-modified", "date")})
                else:
                    f.response = http.Response.make(meta["status"], body, h)
                LOG.write(f"{time.strftime('%H:%M:%S')} HIT {f.response.status_code} {r.method} {f.metadata['asked']} {len(body)}\n")
                f.metadata["hit"] = True; return
        for k in ("If-None-Match", "If-Modified-Since", "Range", "Accept-Encoding"):
            if k in r.headers: del r.headers[k]
        if r.scheme == "http":
            r.scheme = "https"; r.port = 443
    def response(self, f):
        if f.metadata.get("hit"): return
        m, u, r = f.request.method, f.metadata["url"], f.response
        LOG.write(f"{time.strftime('%H:%M:%S')} MISS {r.status_code} {m} {f.metadata['asked']} {len(r.raw_content or b'')}\n")
        if m in ("GET", "HEAD") and r.status_code not in (407, 408, 429, 500, 502, 503, 504):
            h = {k: v for k, v in r.headers.items() if k.lower() not in ("transfer-encoding", "connection", "set-cookie", "alt-svc", "strict-transport-security")}
            p = os.path.join(ROOT, key(m, u))
            open(p + ".body", "wb").write(r.raw_content or b"")
            json.dump({"url": u, "status": r.status_code, "headers": h}, open(p + ".json", "w"))
    def error(self, f):
        LOG.write(f"{time.strftime('%H:%M:%S')} ERROR {f.request.method} {f.metadata.get('asked')} {f.error}\n")
addons = [Cache()]
