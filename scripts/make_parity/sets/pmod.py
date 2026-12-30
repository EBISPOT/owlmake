# pmod.py — the Makefiles of both.txt, which it reads, with the module made by a pattern rule
import re
t=open('both.txt').read().split('=== ')[1:]
out=[]
for c in t:
    name=c.split('\n',1)[0]
    if '_plain_' in name: continue
    c=c.replace(name,'x'+name,1).replace("imports/a_import.owl: mirror/a.owl\n","imports/%_import.owl: mirror/%.owl\n").replace(".PHONY: all_imports mirror-a\n",".PHONY: all_imports mirror-a\n.PRECIOUS: imports/%_import.owl mirror/%.owl\n")
    if name.endswith('_0'): c=c.replace("--- runs\n","--- imports/a_import.owl age=650\nOntology(<http://ex.org/module>)\n--- runs\n")
    runs="all_imports\nIMP=true MIR=true all_imports\nMIR=true all_imports\nIMP=true all_imports\nIMP=false all_imports\nMIR=false all_imports\n-B MIR=false all_imports\n-B MIR=false IMP=false all_imports\n-B IMP=false MIR=true all_imports\nIMP=true MIR=false all_imports\nIMP=true MIR=false imports/a_import.owl\n"
    c=c.split("--- runs\n")[0]+"--- runs\n"+runs
    out.append(c)
open('pmod.txt','w').write(''.join('=== '+c for c in out)); print(len(out))
