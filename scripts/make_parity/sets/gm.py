import itertools
def onto(n): return f"Ontology(<http://ex.org/{n}>)"
out=[];k=0
for shape,src,inside,rec,mod,there,modthere in itertools.product(
    ["pattern","own"],["file","gone","made","phony","nothing"],["in","out"],["cat","script","fail"],["pattern","own"],[1,0],[1,0]):
    if rec=="fail" and src not in("nothing","file"): continue
    if src=="nothing" and rec=="cat": continue
    if src=="nothing" and shape=="pattern": continue
    if mod=="own" and modthere==0 and rec!="cat": continue
    k+=1
    tgt="mirror/%.owl" if shape=="pattern" else "mirror/a.owl"
    st="%" if shape=="pattern" else "a"
    need={"file":f"up/{st}.ofn","gone":f"no/{st}.ofn","made":f"{st}.made","phony":"fetch","nothing":""}[src]
    read={"file":"$<","gone":"$<","made":"$<","phony":"up/a.ofn","nothing":""}[src]
    recipe={"cat":f"\tcat {read} > $@\n\techo made $@ >> runs.txt\n","script":"\tsh get.sh a\n","fail":"\t@echo no mirror && exit 1\n"}[rec]
    r=f"{tgt}: {need}\n{recipe}"
    if inside=="in": r="ifeq ($(MIR),true)\n"+r+"endif\n"
    m="imports/%_import.owl: mirror/%.owl" if mod=="pattern" else "imports/a_import.owl: mirror/a.owl"
    mk=f"MIR = true\nIMP = true\nIMPORTS = a z\nall: imports/a_import.owl imports/z_import.owl\n{m}\n\tcat $< > $@\n\techo made $@ >> runs.txt\n.PRECIOUS: imports/%_import.owl mirror/%.owl\n"
    if mod=="own": mk+="imports/z_import.owl: mirror/z.owl\n\tcat $< > $@\n\techo made $@ >> runs.txt\n"
    mk+=r
    mk+=".PHONY: fetch mirror-z\nfetch:\n\techo fetched >> runs.txt\na.made: up/a.ofn\n\tcat $< > $@\n\techo made $@ >> runs.txt\n"
    mk+="ifeq ($(MIR),true)\nmirror-z:\n\tcat up/z.ofn > tmp/mirror-z.owl\n\techo fetched z >> runs.txt\nmirror/z.owl: mirror-z\n\tcp tmp/mirror-z.owl $@\n\techo made $@ >> runs.txt\nendif\ncut.txt: mirror/a.owl\n\tcat $< > $@\n\techo made $@ >> runs.txt\n"
    files={"up/a.ofn":(onto("a-new"),900),"up/z.ofn":(onto("z-new"),900),"mirror/z.owl":(onto("z-old"),800),"tmp/keep":("k",900),"imports/keep":("k",900),
           "get.sh":(f'echo "{onto("a-script")}" > mirror/$1.owl\necho got $1 >> runs.txt',900)}
    if there: files["mirror/a.owl"]=(onto("a-old"),500)
    if modthere: files["imports/a_import.owl"]=(onto("a-mod"),300)
    out.append(f"=== m{k}_{shape}_{src}_{inside}_{rec}_{mod}_{there}{modthere}\n--- Makefile\n{mk}"+"".join(f"--- {f} age={a}\n{t}\n" for f,(t,a) in files.items())+
      "--- runs\nimports/a_import.owl\nmirror/a.owl\ncut.txt\nall\nMIR=false imports/a_import.owl\nMIR=false mirror/a.owl\nMIR=false all\nIMP=false all\nMIR=false cut.txt\n-B imports/a_import.owl\nall ;; all\n")
open("gm.txt","w").write("".join(out)); print(k)
