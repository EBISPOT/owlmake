"""mitmproxy addon: the first answer to a GET is kept on disk and given to every later one.
Streams nothing; every body is stored whole. Only a complete answer (status 200/3xx/404/410) is kept."""
import hashlib, json, os, time
from mitmproxy import http
from mitmproxy.net.server_spec import ServerSpec
VIA = ServerSpec(("http", ("127.0.0.1", int(os.environ["KEEP_VIA_PORT"]))))
ROOT = os.environ["KEEP_DIR"]
LOG = open(os.path.join(ROOT, "log.tsv"), "a", buffering=1)
def key(req):
    return hashlib.sha256((req.method + " " + req.pretty_url).encode()).hexdigest()
def request(flow):
    if flow.request.scheme == "https" and flow.server_conn.via is None and flow.server_conn.timestamp_start is None:
        flow.server_conn.via = VIA
    if flow.request.method not in ("GET", "HEAD"): return
    # HEAD is answered from a kept GET when there is one
    p = os.path.join(ROOT, hashlib.sha256(("GET " + flow.request.pretty_url).encode()).hexdigest())
    if os.path.exists(p + ".json"):
        m = json.load(open(p + ".json"))
        body = open(p + ".body", "rb").read()
        h = http.Headers([(k.encode(), v.encode()) for k, v in m["headers"]])
        flow.response = http.Response(b"HTTP/1.1", m["status"], b"", h, b"" if flow.request.method == "HEAD" else body, None, time.time(), time.time())
        if flow.request.method == "HEAD": flow.response.headers["content-length"] = str(len(body))
        flow.metadata["kept"] = True
        LOG.write(f"kept\t{m['status']}\t{len(body)}\t{flow.request.method}\t{flow.request.pretty_url}\n")
    elif flow.request.method == "GET":
        # no conditional or partial or coded answers, so what is kept fits every client
        for k in ("if-none-match", "if-modified-since", "range"): flow.request.headers.pop(k, None)
        flow.request.headers["accept-encoding"] = "identity"
def response(flow):
    r = flow.request
    if flow.metadata.get("kept"): return
    body = flow.response.raw_content or b""
    LOG.write(f"new\t{flow.response.status_code}\t{len(body)}\t{r.method}\t{r.pretty_url}\n")
    if r.method != "GET" or flow.response.status_code not in (200, 301, 302, 303, 307, 308, 404, 410): return
    cl = flow.response.headers.get("content-length")
    if cl and int(cl) != len(body): return
    p = os.path.join(ROOT, key(r))
    hs = [(k, v) for k, v in flow.response.headers.items(True) if k.lower() not in ("transfer-encoding", "connection", "content-length", "set-cookie")]
    hs.append(("content-length", str(len(body))))
    open(p + ".body.part", "wb").write(body); os.rename(p + ".body.part", p + ".body")
    json.dump({"url": r.pretty_url, "status": flow.response.status_code, "headers": hs}, open(p + ".json.part", "w")); os.rename(p + ".json.part", p + ".json")
