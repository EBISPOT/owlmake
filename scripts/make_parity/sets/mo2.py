# genmo2.py — mirrors whose rule two switches decide, ODK's own shape, a switch of the repository's own
import os
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mo.py")).read().split("files=[")[0])
files=[("up/a.ofn",900,"a-new"),("up/b.ofn",900,"b-up"),("up/z.ofn",900,"z-new")]
def ru(tag,src): return f"mirror/z.owl: {src}\n\tcat {src} > $@\n\techo {tag} $@ >> runs.txt\n"
ODK=".PHONY: mirror-z\nmirror-z: | tmp\n\tcat up/z.ofn > $(TMPDIR)/$@.owl\n\techo fetched z >> runs.txt\nmirror/z.owl: mirror-z | $(MIRRORDIR)\n\tif [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo \"Mirror identical, ignoring.\"; else echo \"Mirrors different, updating.\" && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi\ntmp $(MIRRORDIR):\n\tmkdir -p $@\n"
ODK=ODK.replace("mirror/z.owl: mirror-z","$(MIRRORDIR)/%.owl: mirror-%")
V="TMPDIR = tmp\nMIRRORDIR = mirror\n"
def iff(f,v,a,b=""): return f"ifeq ($({f}),{v})\n{a}"+(f"else\n{b}" if b else "")+"endif\n"
S=[]
S.append(("odk_out_pfetch",V+iff("MIR","true",ODK)+rules["pfetch"]))
S.append(("odk_out_pfile",V+iff("MIR","true",ODK)+rules["pfile"]))
S.append(("odk_out_pnone",V+iff("MIR","true",ODK)+rules["pnone"]))
S.append(("odk_else_file",V+iff("MIR","true",ODK,rules["file"])))
CUST=".PHONY: mirror-z\nmirror-z:\n\tcat up/b.ofn > tmp/mirror-z.owl\n\techo fetched b >> runs.txt\nmirror/z.owl: mirror-z\n\tcp tmp/mirror-z.owl $@\n\techo placed $@ >> runs.txt\n"
S.append(("odk_else_phony",V+iff("MIR","true",ODK,CUST)))
S.append(("phony_else_odk",V+iff("MIR","true",CUST,ODK)))
S.append(("odk_big_large",V+"BIG = true\n"+iff("BIG","true",ODK.split("mirror-z: |")[0]+"mirror-z: |"+ODK.split("mirror-z: |")[1].split("$(MIRRORDIR)/%.owl")[0])+"$(MIRRORDIR)/%.owl"+ODK.split("$(MIRRORDIR)/%.owl")[1].replace("tmp $(MIRRORDIR):\n\tmkdir -p $@\n","")+"\ntmp $(MIRRORDIR):\n\tmkdir -p $@\n"))
S.append(("odk_alone",V+iff("MIR","true",ODK)))
S.append(("alone_phony",iff("MIR","true",rules["phony"])))
S.append(("alone_file",iff("MIR","true",rules["file"])))
S.append(("big_else",iff("BIG","true",ru("big","up/z.ofn"),ru("small","up/b.ofn"))))
S.append(("big_else_mir",iff("MIR","true",iff("BIG","true",ru("big","up/z.ofn"),ru("small","up/b.ofn")))))
S.append(("mir_big",iff("MIR","true",ru("mir","up/z.ofn"),iff("BIG","true",ru("big","up/b.ofn"),ru("small","up/a.ofn")))))
S.append(("vars",iff("MIR","true","A = up/z.ofn\n","A = up/b.ofn\n")+iff("BIG","true","B = up/a.ofn\n","B = z.made\n")+"mirror/z.owl: $(A) $(B)\n\tcat $< > $@\n\techo vars $^ >> runs.txt\n"))
S.append(("vars_steps",iff("MIR","true","A = up/z.ofn\n","A = up/b.ofn\n")+iff("BIG","true","B = one\n","B = two\n")+"mirror/z.owl: up/z.ofn\n\tcat $(A) > $@\n\techo $(B) $@ >> runs.txt\n"))
S.append(("imp_else",iff("IMP","true",ru("imp","up/z.ofn"),ru("noimp","up/b.ofn"))))
S.append(("imp_mir",iff("MIR","true",iff("IMP","true",ru("both","up/z.ofn"),ru("mironly","up/b.ofn")),iff("IMP","true",ru("imponly","up/a.ofn")))))
S.append(("imp_out",iff("IMP","true",iff("MIR","true",rules["phony"]))+rules["pfile"]))
S.append(("imp_alone",iff("IMP","true",ru("imp","up/z.ofn"))))
S.append(("imp_file_mir",iff("IMP","true",iff("MIR","true",ru("imp","up/z.ofn")))))
S.append(("big_alone",iff("BIG","true",ru("big","up/z.ofn"))))
S.append(("big_out",iff("BIG","true",ru("big","up/z.ofn"))+rules["pfetch"]))
S.append(("same_both",iff("MIR","true",rules["file"],rules["file"])))
S.append(("recipe_test",rules["file"].replace("cat $< > $@","if [ $(MIR) = true ]; then cat $< > $@; fi")+iff("MIR","true","X = 1\n")))
S.append(("recipe_else",iff("MIR","true",rules["phony"],rules["file"].replace("cat $< > $@","if [ $(MIR) = true ]; then cat $< > $@; fi"))))
S.append(("rec_else","mirror/z.owl: up/z.ofn\n\tif [ $(MIR) = true ]; then cat up/z.ofn > $@; else cat up/b.ofn > $@; fi\n\techo rec $@ >> runs.txt\n"))
S.append(("rec_both","mirror/z.owl: up/z.ofn\n\tif [ $(MIR) = true ] && [ $(IMP) = true ]; then cat up/z.ofn > $@; fi\n"))
S.append(("rec_imp_else","mirror/z.owl: up/z.ofn\n\tif [ $(MIR) = true ] && [ $(IMP) = true ]; then cat up/z.ofn > $@; else cat up/b.ofn > $@; fi\n"))
S.append(("rec_phony",".PHONY: mirror-z\nmirror-z:\n\tif [ $(MIR) = true ]; then cat up/z.ofn > tmp/mirror-z.owl; else cat up/b.ofn > tmp/mirror-z.owl; fi\nmirror/z.owl: mirror-z\n\tcp tmp/mirror-z.owl $@\n"))
S.append(("fetch_only_in",iff("MIR","true",".PHONY: mirror-z\nmirror-z:\n\tcat up/z.ofn > tmp/mirror-z.owl\n\techo fetched z >> runs.txt\n",".PHONY: mirror-z\nmirror-z:\n\techo nothing >> runs.txt\n")+"mirror/z.owl: mirror-z\n\tif [ -f tmp/mirror-z.owl ]; then cp tmp/mirror-z.owl $@; fi\n\techo made $@ >> runs.txt\n"))
runs=["all","MIR=false all","MIR=true all","MIR=false mirror/z.owl","MIR=false cut.txt","MIR=true cut.txt","MIR=false IMP=false all","IMP=false all","IMP=false cut.txt","-B MIR=false cut.txt","MIR=false all ;; all","MIR=false all ;; MIR=false all"]
big=["BIG=false all","BIG=false MIR=false all","BIG=true MIR=false cut.txt","BIG=false cut.txt","BIG=true all","BIG=false MIR=false IMP=false cut.txt"]
out=[];n=0
for d in ("true","false"):
  for name,mk in S:
    for old in ("11","10","01","00"):
        n+=1
        r=runs+(big if "BIG" in mk else [])
        out.append(f"=== p{n}_{d}_{name}_{old}\n--- Makefile\nMIR = {d}\n"+("BIG = true\n" if "BIG" in mk else "")+HEAD+mk)
        for f,a,t in files: out.append(f"--- {f} age={a}\nOntology(<http://ex.org/{t}>)\n")
        out.append("--- tmp/keep age=900\nk\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
        if old[0]=="1": out.append("--- mirror/z.owl age=500\nOntology(<http://ex.org/z-old>)\n")
        if old[1]=="1": out.append("--- imports/z_import.owl age=300\nOntology(<http://ex.org/z-mod>)\n")
        out.append("--- runs\n"+"\n".join(r)+"\n")
open("mo2.txt","w").write("".join(out)); print(n)
