# genmo.py — mirrors whose rule is another one (or none) under the other value of MIR
import itertools
HEAD='''IMP = true
IMPORTS = a z
all: imports/a_import.owl imports/z_import.owl
imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl mirror/%.owl
mirror/a.owl: up/a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
cut.txt: mirror/z.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PHONY: fetch
fetch:
	echo fetched >> runs.txt
z.made: up/z.ofn
	cat $< > $@
	echo made $@ >> runs.txt
'''
R='\n\techo by {t} >> runs.txt\n'
rules={
 "phony": ".PHONY: mirror-z\nmirror-z:\n\tcat up/z.ofn > tmp/mirror-z.owl\n\techo fetched z >> runs.txt\nmirror/z.owl: mirror-z\n\tcp tmp/mirror-z.owl $@\n\techo made $@ >> runs.txt\n",
 "file": "mirror/z.owl: up/z.ofn\n\tcat $< > $@\n\techo filed $@ >> runs.txt\n",
 "bare": "mirror/z.owl:\n\tcat up/b.ofn > $@\n\techo bare $@ >> runs.txt\n",
 "force": "mirror/z.owl: fetch\n\tcat up/b.ofn > $@\n\techo forced $@ >> runs.txt\n",
 "made": "mirror/z.owl: z.made\n\tcat $< > $@\n\techo frommade $@ >> runs.txt\n",
 "pfetch": "mirror/%.owl: fetch\n\tcat up/b.ofn > $@\n\techo pforced $@ >> runs.txt\n",
 "pfile": "mirror/%.owl: up/%.ofn\n\tcat $< > $@\n\techo pfile $@ >> runs.txt\n",
 "pnone": "mirror/%.owl: up/%.missing\n\tcat $< > $@\n\techo pnone $@ >> runs.txt\n",
 "pmade": "mirror/%.owl: %.made\n\tcat $< > $@\n\techo pmade $@ >> runs.txt\n",
 "none": "",
}
files=[("up/a.ofn",900,"a-new"),("up/b.ofn",900,"b-up"),("up/z.ofn",900,"z-new")]
runs=["all","MIR=false all","MIR=true all","MIR=false mirror/z.owl","MIR=false cut.txt","MIR=true cut.txt","MIR=false IMP=false all","-B MIR=false cut.txt","MIR=false all ;; all","--keep%20mirrors"]
runs=runs[:-1]
shapes=[]
for dflt in ("true","false"):
    for on in ("phony","file","bare","made","none"):
        for off in ("else","outside"):
            for o in (("force","file","bare","made","pfetch","pfile","pnone","phony") if off=="else" else ("pfetch","pfile","pnone","pmade")):
                if off=="else" and o==on: continue
                shapes.append((dflt,on,off,o))
out=[]
n=0
for (d,on,off,o) in shapes:
    for old in ("11","10","01","00"):   # mirror there, module there
        n+=1
        mk=f"MIR = {d}\n"+HEAD
        if off=="else": mk+="ifeq ($(MIR),true)\n"+(rules[on] or "NOTHING = 1\n")+"else\n"+rules[o]+"endif\n"
        else: mk+=rules[o]+"ifeq ($(MIR),true)\n"+(rules[on] or "NOTHING = 1\n")+"endif\n"
        out.append(f"=== o{n}_{d}_{on}_{off}_{o}_{old}\n--- Makefile\n{mk}")
        for f,a,t in files: out.append(f"--- {f} age={a}\nOntology(<http://ex.org/{t}>)\n")
        out.append("--- tmp/keep age=900\nk\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
        if old[0]=="1": out.append("--- mirror/z.owl age=500\nOntology(<http://ex.org/z-old>)\n")
        if old[1]=="1": out.append("--- imports/z_import.owl age=300\nOntology(<http://ex.org/z-mod>)\n")
        out.append("--- runs\n"+"\n".join(runs)+"\n")
open("mo.txt","w").write("".join(out)); print(n, n*len(runs)*2)
