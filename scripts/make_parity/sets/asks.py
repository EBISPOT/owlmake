import itertools
T={"mir":"[ $(MIR) = true ]","imp":"[ $(IMP) = true ]","both":"[ $(MIR) = true ] && [ $(IMP) = true ]","none":None}
out=[];n=0
for mir,imp in (("true","true"),("false","true"),("true","false")):
  for shape in ("own","named","pattern"):
    for t in T:
      for more in (0,1):
        for cond in ("free","mir","name"):
          if shape=="own" and cond=="name": continue
          n+=1
          def r(c): return (f"\tif {T[t]}; then {c}; fi\n" if T[t] else f"\t{c}\n")+("\techo \"ran $@\" >> runs.txt\n" if more else "")
          m=f"IMP = {imp}\nMIR = {mir}\nIMPORTS = a\nTMPDIR = tmp\nMIRRORDIR = mirror\nall: imports/a_import.owl\nimports/a_import.owl: mirror/a.owl\n\tcp $< $@\n\techo module >> runs.txt\ncut.txt: mirror/a.owl\n\tcp $< $@\n"
          if shape=="own": f="mirror/a.owl: up/a.txt\n"+r("cp up/a.txt $@"); nm=""
          else:
            nm=".PHONY: mirror-a\nmirror-a:\n"+r("cp up/a.txt tmp/mirror-a.owl")
            i="if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo \"Mirror identical, ignoring.\"; else echo \"Mirrors different, updating.\" && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi"
            f=("mirror/a.owl: mirror-a\n\tif [ -f tmp/mirror-a.owl ]; then cp tmp/mirror-a.owl $@; fi\n" if shape=="named" else "$(MIRRORDIR)/%.owl: mirror-%\n\t"+i+"\n")
          w=lambda x:"ifeq ($(MIR),true)\n"+x+"endif\n"
          m+=(w(nm) if cond=="name" else nm)+(w(f) if cond=="mir" else f)
          for there in (0,1):
            out.append(f"=== k{n}_{mir}_{imp}_{shape}_{t}_{more}_{cond}_{there}\n--- Makefile\n{m}--- up/a.txt age=600\nOntology(<http://ex.org/new>)\n--- tmp/keep age=900\nk\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
            if there: out.append("--- mirror/a.owl age=700\nOntology(<http://ex.org/old>)\n")
            out.append("--- runs\n"+"\n".join(["all"]+[f"{v} {g}" for v in ("MIR=false","IMP=false","MIR=false IMP=false","MIR=true","MIR=true IMP=true") for g in ("all","mirror/a.owl","cut.txt")])+"\n")
open("asks.txt","w").write("".join(out)); print(len([x for x in out if x.startswith("===")]),n)
