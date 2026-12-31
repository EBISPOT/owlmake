"""lost.py HEAD DEV SET…: the sets of needs_and_ways.py on one binary and, for each Makefile with a build that is not as
make's, on another: how many builds the first loses and wins. Results go to $OUT (./lost), a line a set to $OUT/log and
the lost ones to $OUT/SET.lost.json. J is how many Makefiles run at once, MAKE_441 a GNU Make 4.4.1 for the -1.7 sets."""
import sys,json,os,time,multiprocessing,collections
sys.dont_write_bytecode=True
import beside_make as b, needs_and_ways as sets
M441=os.environ.get("MAKE_441","make"); J=int(os.environ.get("J","3")); W=os.environ.get("OUT","lost")+"/"; os.makedirs(W,exist_ok=True)
make=lambda c: M441 if c.get("make")=="4.4.1" else "make"
def load(p): return json.load(open(p)) if os.path.exists(p) else {}
def go(cases,om,into,known):
    done=load(into); out=done.get("out",{}); made=done.get("made",{}); had=set(done.get("cases",[]))
    todo=[c for c in cases if c["id"] not in had]
    for i in range(0,len(todo),120):
        part=todo[i:i+120]; jobs=[(c,om,make(c),{k:known[k] for n,_,_ in b.runs(c) if (k:=b.key(c,n,make(c))) in known}) for c in part]
        with multiprocessing.Pool(J) as pool:
            for o,m in pool.imap_unordered(b.one_case,jobs,chunksize=2): out.update(o); made.update(m)
        had|={c["id"] for c in part}; json.dump({"out":out,"made":made,"cases":sorted(had)},open(into+".tmp","w")); os.replace(into+".tmp",into)
    return out,made
if __name__=="__main__":
    head,dev=sys.argv[1:3]
    for x in sys.argv[3:]:
        t=time.time(); cases=list(sets.cases(x)); out,made=go(cases,head,W+x+".head.json",{})
        n=collections.Counter(v[0] for v in out.values()); bad={k.split(" | ")[0] for k,v in out.items() if v[0]!="same"}
        u=time.time(); old,_=go([c for c in cases if c["id"] in bad],dev,W+x+".dev.json",made)
        lost=[k for k,v in out.items() if v[0]!="same" and old.get(k,["?"])[0]=="same"]
        won=[k for k,v in out.items() if v[0]=="same" and old.get(k,["same"])[0]!="same"]
        line=f"{x}: {n['same']} of {sum(n.values())} as make's {dict(n)}; {len(bad)} cases on dev: {len(lost)} lost, {len(won)} won there; {u-t:.0f}s + {time.time()-u:.0f}s"
        open(W+"log","a").write(line+"\n"); json.dump(lost,open(W+x+".lost.json","w"))
