"""put_cache.py URL FILE: have the proxy answer URL with FILE."""
import hashlib, json, sys
u, f = sys.argv[1:3]; b = open(f, "rb").read(); C = "/home/user/uberon-work/proxy/cache/"
for m, body in (("GET", b), ("HEAD", b"")):
    k = hashlib.sha256(f"{m} {u}".encode()).hexdigest()
    open(C + k + ".body", "wb").write(body)
    json.dump({"url": u, "status": 200, "headers": {"Content-Type": "text/plain", "ETag": '"%s"' % hashlib.md5(b).hexdigest(), "Content-Length": str(len(b))}}, open(C + k + ".json", "w"))
