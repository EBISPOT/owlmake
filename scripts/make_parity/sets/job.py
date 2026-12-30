# genjob.py — a release under several jobs, some of whose files need import modules
import itertools
def mk(fail, mir, extra, names):
    t={"a":0.2,"b":0.2}
    out="ONT = x\nMIR = true\nIMP = true\nIMPORTS = a b\nASSETS = x.owl y.owl w.owl z.owl p.owl v.owl\nRELEASE_ASSETS = $(ASSETS)\nall: $(ASSETS)\n.PRECIOUS: mirror/%.owl q.txt\n"
    needs={"x":"src.txt","y":"src.txt imports/a_import.owl","w":"src.txt imports/b_import.owl","z":"imports/b_import.owl late.txt imports/a_import.owl last.txt","p":"q.txt","v":"x.owl imports/a_import.owl"}
    for n,d in needs.items(): out+=f"{n}.owl: {d}\n\tsleep 0.2\n\tcat $^ > $@\n"
    out+="q.txt: imports/a_import.owl\n\tsleep 0.2\n\tcat $^ > $@\nlate.txt last.txt: src.txt\n\tsleep 0.2\n\tcat $^ > $@\n"
    out+="ifeq ($(IMP),true)\n"
    for m in "ab":
        body = "\tsleep 0.5\n\tfalse\n" if m in fail else "\tsleep 0.2\n"
        more = {"none":"","terms":f" {m}_terms.txt","other":" imports/b_import.owl" if m=="a" else ""}[extra]
        out+=f"imports/{m}_import.owl: mirror/{m}.owl{more}\n{body}\tcat $< > $@\n"
    out+="endif\n%_terms.txt: src.txt\n\tcat $^ > $@\n"
    if mir: out+="ifeq ($(MIR),true)\nmirror/a.owl: up/a.txt\n\tcat $< > $@\nmirror/b.owl: up/b.txt\n\tcat $< > $@\nendif\n"
    return out
out=[];n=0;runs=0
goals=["x y","y x","y w x","w y","z x","x z","p x w","v w","v y x","all","z y","p y w"]
for fail in ("","a","b","ab"):
  for mir in (0,1):
    for extra in ("none","terms","other"):
      n+=1
      out.append(f"=== j{n}_{fail or 'none'}_{'mirrors' if mir else 'nomir'}_{extra}\n--- Makefile\n{mk(fail,mir,extra,'')}--- src.txt age=900\nOntology(<http://ex.org/src>)\n--- up/a.txt age=800\nOntology(<http://ex.org/a>)\n--- up/b.txt age=800\nOntology(<http://ex.org/b>)\n--- imports/keep age=900\nk\n--- mirror/keep age=900\nk\n")
      if not mir: out.append("--- mirror/a.owl age=700\nOntology(<http://ex.org/a>)\n--- mirror/b.owl age=700\nOntology(<http://ex.org/b>)\n")
      out.append("--- runs\n")
      for g in goals:
        for j in ("-j2","-j2 -k","-j3","-j3 -k","-k","-j1"):
          out.append(f"{j} "+" ".join(x if x=="all" else x+".owl" for x in g.split())+"\n"); runs+=1
open("job.txt","w").write("".join(out)); print(n,runs*2)
