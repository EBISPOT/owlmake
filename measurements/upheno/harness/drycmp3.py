import re,sys,collections
M="/home/user/measure/"+(sys.argv[1] if len(sys.argv)>1 else "dry")
t=[l.strip() for l in open(M+"/targets.txt")]
st={s:dict(l.rstrip("\n").rsplit("\t",1) for l in open(f"{M}/{s}.status")) for s in("odk","om")}
def paths(p):
    s=open(p,errors="replace").read().replace("\\\n"," ")
    s="\n".join(l for l in s.split("\n") if not re.match(r"make(\[\d+\])?: |\s*#",l))
    drop=lambda x: x.endswith(".jar") or ".tmp." in x or x.endswith(".tmp") or x in ("definitions.ofn","catalog-v001.xml","/upheno-pattern.owl","upheno-odk.yaml") or re.match(r"tmp/mirror-",x)
    return {x for x in {re.sub(r"/+","/",x).rstrip("/") for x in re.findall(r"[A-Za-z0-9_.@%+/-]+\.(?:owl|obo|json|ofn|tsv|txt|csv|sparql|ru|yaml|xlsx|jar|db|md|ttl|py|new|old|xml)\b",s) if "://" not in x and not x.startswith("//")} if not drop(x)}
c=collections.Counter(); bad=[]
for i,n in enumerate(t,1):
    a,b=paths(f"{M}/odk/{i:04d}"),paths(f"{M}/om/{i:04d}")
    ok=a==b and st["odk"].get(n)==st["om"].get(n); c[ok]+=1
    if not ok: bad.append((i,n,st["odk"].get(n),st["om"].get(n),"odk only",sorted(a-b)[:6],"om only",sorted(b-a)[:6]))
print(c)
for b in bad: print(*b)
