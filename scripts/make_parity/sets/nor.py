# nor.py — a rule without a recipe for a mirror, in the else of ifeq ($(MIR),true) or beside it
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
.PHONY: fetch write-z
fetch:
	echo fetched >> runs.txt
write-z:
	cat up/b.ofn > mirror/z.owl
	echo wrote >> runs.txt
z.made: up/z.ofn
	cat $< > $@
	echo made $@ >> runs.txt
'''
rules={
 "phony": ".PHONY: mirror-z\nmirror-z:\n\tcat up/z.ofn > tmp/mirror-z.owl\n\techo fetched z >> runs.txt\nmirror/z.owl: mirror-z\n\tcp tmp/mirror-z.owl $@\n\techo made $@ >> runs.txt\n",
 "file": "mirror/z.owl: up/z.ofn\n\tcat $< > $@\n\techo filed $@ >> runs.txt\n",
 "rfetch": "mirror/z.owl: fetch\n", "rfile": "mirror/z.owl: up/z.ofn\n", "rmade": "mirror/z.owl: z.made\n", "roo": "mirror/z.owl: | fetch\n", "rwrite": "mirror/z.owl: write-z\n",
 "rphony": ".PHONY: mirror-z\nmirror-z:\n\tcat up/z.ofn > mirror/z.owl\n\techo fetched z >> runs.txt\nmirror/z.owl: mirror-z\n",
 "rapart": ".PHONY: mirror-z\nmirror-z:\n\tcat up/z.ofn > tmp/mirror-z.owl\n\techo fetched z >> runs.txt\nmirror/z.owl: | fetch\n",
}
files=[("up/a.ofn",900,"a-new"),("up/b.ofn",900,"b-up"),("up/z.ofn",900,"z-new")]
runs=["all","MIR=false all","MIR=true all","MIR=false mirror/z.owl","MIR=false cut.txt","MIR=true cut.txt","MIR=false IMP=false all","-B MIR=false cut.txt","MIR=false all ;; all"]
out=[];n=0
for on in ("phony","file"):
  for off in ("else","outside"):
    for o in ("rfetch","rfile","rmade","roo","rwrite","rphony","rapart"):
      if on=="phony" and o in("rphony","rapart") and off=="outside": continue
      for old in ("11","10","01","00"):
        n+=1
        mk="MIR = true\n"+HEAD
        if off=="else": mk+="ifeq ($(MIR),true)\n"+rules[on]+"else\n"+rules[o]+"endif\n"
        else: mk+=rules[o]+"ifeq ($(MIR),true)\n"+rules[on]+"endif\n"
        out.append(f"=== r{n}_{on}_{off}_{o}_{old}\n--- Makefile\n{mk}")
        for f,a,t in files: out.append(f"--- {f} age={a}\nOntology(<http://ex.org/{t}>)\n")
        out.append("--- tmp/keep age=900\nk\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
        if old[0]=="1": out.append("--- mirror/z.owl age=500\nOntology(<http://ex.org/z-old>)\n")
        if old[1]=="1": out.append("--- imports/z_import.owl age=300\nOntology(<http://ex.org/z-mod>)\n")
        out.append("--- runs\n"+"\n".join(runs)+"\n")
open("nor.txt","w").write("".join(out)); print(n, n*len(runs)*2)
