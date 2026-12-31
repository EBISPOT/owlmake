"""shrink.py HEAD DEV SET CASE RUN: the smallest Makefile and files that DEV builds as make does and HEAD does not, for a
build that `lost.py` lists, such as `mirrors mirrors-1-36 'mirror: IMP=false MIR=true all'`."""
import sys,os,re,copy,json
sys.dont_write_bytecode=True
import beside_make as b, needs_and_ways as sets
head,dev,x,cid,which=sys.argv[1:6]
st,run=which.split(":",1); run=run.split()
c=next(c for c in sets.cases(x) if c["id"]==cid)
def lost(mk,files):
    k={"id":"x","makefile":mk,"states":{"s":files},"runs":[run]}
    o,m=b.one_case((k,head,"make",{})); v=[v for q,v in o.items() if q.endswith("alone")][0]
    if v[0] in ("same","refused"): return None
    o,_=b.one_case((k,dev,"make",m)); w=[v for q,v in o.items() if q.endswith("alone")][0]
    if w[0]!="same": return None
    t=list(m.values())[0]; return v,t
def blocks(mk):
    out=[]
    for l in mk.split("\n"):
        if l.startswith("\t") and out: out[-1].append(l)
        elif l: out.append([l])
    return out
bl=blocks(c["makefile"]); fs=dict(c["states"][st]); join=lambda bl:"\n".join("\n".join(q) for q in bl)+"\n"
assert lost(c["makefile"],fs); moved=True
def cut():
    global bl,fs
    # conditionals whole: ifeq..endif out of the way
    for i,q in enumerate(bl):
        if q[0].startswith("if"):
            d=0
            for j in range(i,len(bl)):
                d+=bl[j][0].startswith("if"); d-=bl[j][0].startswith("endif")
                if d==0: break
            t=bl[:i]+bl[j+1:]
            if lost(join(t),fs): bl=t; return True
            if not any(z[0].startswith(("else","if","endif")) for z in bl[i+1:j]):
                t=bl[:i]+bl[i+1:j]+bl[j+1:]
                if lost(join(t),fs): bl=t; return True
    for i in range(len(bl)):
        if bl[i][0].startswith(("if","endif")): continue
        t=bl[:i]+bl[i+1:]
        if lost(join(t),fs): bl=t; return True
    for i,q in enumerate(bl):
        for j in range(1,len(q)):
            t=copy.deepcopy(bl); del t[i][j]
            if lost(join(t),fs): bl=t; return True
        if ":" in q[0] and not q[0].startswith("if") and "=" not in q[0]:
            w=q[0].split(); at=next(j for j,z in enumerate(w) if ":" in z)
            for j in range(at+1,len(w)):
                t=copy.deepcopy(bl); t[i][0]=" ".join(w[:j]+w[j+1:])
                if lost(join(t),fs): bl=t; return True
    for f in list(fs):
        t={k:v for k,v in fs.items() if k!=f}
        if lost(join(bl),t): fs=t; return True
while cut(): pass
v,t=lost(join(bl),fs); print("==",cid,"|",st,"|",*run); print(join(bl)+"files:",{k:(z[0][:12],z[1]) for k,z in fs.items()}); print("make ok",t["ok"],"left",sorted(t["files"]),t["said"].strip().split("\n")[-1][:120]); print("head",v)
