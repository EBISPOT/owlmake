# gensay.py — a rule that makes no file for a mirror, beside the MIR conditional or in the recipe
HEAD='''MIR = true
IMP = true
IMPORTS = a z
all: imports/a_import.owl imports/z_import.owl
{mod}
{prec}
cut.txt: mirror/z.owl
	echo cut >> runs.txt
	echo made > $@
read.txt: mirror/z.owl
	echo read >> runs.txt
	cat $< > $@
'''
mods={"pat":"imports/%_import.owl: mirror/%.owl\n\techo module $@ >> runs.txt\n\techo 'Ontology(<http://ex.org/m>)' > $@","own":"imports/a_import.owl: mirror/a.owl\n\techo module $@ >> runs.txt\n\techo 'Ontology(<http://ex.org/m>)' > $@\nimports/z_import.owl: mirror/z.owl\n\techo module $@ >> runs.txt\n\techo 'Ontology(<http://ex.org/m>)' > $@"}
precs={"kept":".PRECIOUS: mirror/%.owl imports/%_import.owl","none":""}
on={"own":"mirror/a.owl mirror/z.owl:\n\techo making $@ >> runs.txt\n\techo 'Ontology(<http://ex.org/new>)' > $@\n",
    "pat":"mirror/%.owl: up/%.ofn\n\techo making $@ >> runs.txt\n\tcat $< > $@\n",
    "phony":".PHONY: mirror-a mirror-z\nmirror-a mirror-z:\n\techo fetching $@ >> runs.txt\n\techo 'Ontology(<http://ex.org/new>)' > tmp/$@.owl\nmirror/%.owl: mirror-%\n\tcp tmp/mirror-$*.owl $@\n"}
off={"epat":"mirror/%.owl:\n\t@echo \"Not refreshing $@ (MIR=$(MIR)).\"\n","eown":"mirror/a.owl mirror/z.owl:\n\t@echo \"Not refreshing $@.\"\n","epatlog":"mirror/%.owl:\n\t@echo \"Not refreshing $@.\"\n\techo said $@ >> runs.txt\n","enone":"NOTHING = 1\n"}
runs=["MIR=false all","MIR=false cut.txt","MIR=false read.txt","MIR=false mirror/z.owl","MIR=false mirror/other.owl","MIR=false IMP=false all","-B MIR=false all","MIR=false all ;; MIR=false all","MIR=false -k all read.txt","all","MIR=false -j2 all cut.txt"]
out=[];n=0
for m in mods:
  for p in precs:
    for o in on:
      for f in off:
        for old in ("11","10","01","00"):
          n+=1
          mk=HEAD.format(mod=mods[m],prec=precs[p])+"ifeq ($(MIR),true)\n"+on[o]+"else\n"+off[f]+"endif\n"
          out.append(f"=== s{n}_{m}_{p}_{o}_{f}_{old}\n--- Makefile\n{mk}")
          for x in "az": out.append(f"--- up/{x}.ofn age=900\nOntology(<http://ex.org/{x}>)\n")
          out.append("--- tmp/keep age=900\nk\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
          if old[0]=="1": out.append("--- mirror/z.owl age=500\nOntology(<http://ex.org/z-old>)\n--- mirror/a.owl age=500\nOntology(<http://ex.org/a-old>)\n")
          if old[1]=="1": out.append("--- imports/z_import.owl age=300\nOntology(<http://ex.org/z-mod>)\n--- imports/a_import.owl age=300\nOntology(<http://ex.org/a-mod>)\n")
          out.append("--- runs\n"+"\n".join(runs)+"\n")
open("say.txt","w").write("".join(out)); print(n,n*len(runs)*2)
