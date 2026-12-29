import sys
W="/home/user/uberon-work/results/"
def rd(p): return {l.split("\t")[0]:l.rstrip("\n").split("\t")[1:] for l in open(W+p)}
def wrote(n):
    a,b=rd(n+".before"),rd(n+".after"); return {f:b[f][2] for f in b if f not in a or a[f][1:]!=b[f][1:]}
SKIP=lambda f: "/plugins/" in f or f.endswith((".info","owlmake.yaml"))
for c in ("u1","u2","c1","c2"):
    r=wrote(c+"-ref.odk")
    r={f:h for f,h in r.items() if not SKIP(f)}
    for t in sys.argv[1:]:
        o={f:h for f,h in wrote(f"{c}-{t}.om").items() if not SKIP(f)}
        br=[f for f in r if "/bridge/" in f]
        print(c,t,"odk wrote",len(r),"om",len(o),"| same",sum(o.get(f)==h for f,h in r.items()),"| bridges",sum(o.get(f)==r[f] for f in br),"of",len(br),"|",open(W+f"{c}-{t}.om.meta").read()[:45].strip(),"| odk",open(W+c+"-ref.odk.meta").read()[:45].strip())
        for f in sorted(set(r)|set(o)):
            if r.get(f)!=o.get(f): print("    ",f,"different" if f in r and f in o else ("only odk" if f in r else "only om"))
