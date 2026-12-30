import ast, glob, os, re, sys
std=set(sys.stdlib_module_names)
for r in sorted(os.listdir("clones")):
    mk="".join(open(f,errors="replace").read() for f in glob.glob(f"clones/{r}/**/src/ontology/*akefile",recursive=True))
    out={}
    for f in glob.glob(f"clones/{r}/**/*.py",recursive=True):
        n=os.path.basename(f)
        if n not in mk: continue
        t=open(f,errors="replace").read()
        m=set(x.split(".")[0] for x in re.findall(r"^\s*(?:import|from)\s+([\w.]+)",t,re.M))
        loc={os.path.basename(g)[:-3] for g in glob.glob(os.path.dirname(f)+"/*.py")}
        m-=std|loc
        if m: out[n]=sorted(m)
    pl=[os.path.basename(f) for f in glob.glob(f"clones/{r}/**/*.pl",recursive=True) if os.path.basename(f) in mk]
    if out or pl: print(r,out,"perl:",sorted(set(pl)))
