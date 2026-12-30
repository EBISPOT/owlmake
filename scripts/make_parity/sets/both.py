import itertools
# recipes that test both switches, by the defaults, the test of the stage, where the else stands
T={"both":"[ $(MIR) = true ] && [ $(IMP) = true ]","mir":"[ $(MIR) = true ]","imp":"[ $(IMP) = true ]"}
out=[];n=0
for imp,mir in itertools.product(("true","false"),repeat=2):
  for t in T:
    for els in ("pat","none","own"):
      for mod in ("test","plain","ifeq"):
        n+=1
        m=f"IMP = {imp}\nMIR = {mir}\nIMPORTS = a\nTMPDIR = tmp\nMIRRORDIR = mirror\n.PHONY: all_imports mirror-a\nall_imports: imports/a_import.owl\n"
        r={"test":"\tif [ $(IMP) = true ]; then cp $< $@; fi\n\techo \"module $@\" >> runs.txt\n","plain":"\tcp $< $@\n\techo \"module $@\" >> runs.txt\n","ifeq":"\tcp $< $@\n\techo \"module $@\" >> runs.txt\n"}[mod]
        rule=f"imports/a_import.owl: mirror/a.owl\n{r}"
        m+= f"ifeq ($(IMP),true)\n{rule}endif\n" if mod=="ifeq" else rule
        m+=f"mirror-a:\n\tif {T[t]}; then cp up/a.txt tmp/mirror-a.owl; fi\n\techo \"stage\" >> runs.txt\n"
        inst="mirror/%.owl: mirror-%\n\tcp tmp/mirror-$*.owl $@\n"
        e={"pat":"else\nmirror/%.owl:\n\t@echo \"Not refreshing $@\"\n","own":"else\nmirror/a.owl:\n\t@echo \"Not refreshing $@\"\n","none":""}[els]
        m+=f"ifeq ($(MIR),true)\n{inst}{e}endif\n"
        for there in (0,1):
          out.append(f"=== b{n}_{imp}_{mir}_{t}_{els}_{mod}_{there}\n--- Makefile\n{m}--- up/a.txt age=900\nOntology(<http://ex.org/new>)\n--- tmp/keep age=900\nk\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
          if there: out.append("--- mirror/a.owl age=700\nOntology(<http://ex.org/old>)\n")
          out.append("--- runs\nall_imports\nIMP=true MIR=true all_imports\nIMP=true all_imports\nMIR=true all_imports\nIMP=false all_imports\nMIR=false all_imports\nIMP=false MIR=false all_imports\nIMP=true MIR=false all_imports\nIMP=false MIR=true all_imports\nIMP=true MIR=true mirror/a.owl\nMIR=false IMP=true mirror/a.owl\n")
open("both.txt","w").write("".join(out)); print(len(out),n)
