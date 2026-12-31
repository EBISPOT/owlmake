"""ages.txt: a target, a mirror or a module that what it needs writes on the way."""
out=[]
kinds={"plain":("out/a.txt","out/m.txt"),"mirror":("mirror/z.owl","imports/z_import.owl"),"module":("imports/z_import.owl","out/m.txt")}
for kind,(t,m) in kinds.items():
    for bar in ("| ",""):
        for phony in (True,False):
            for src in ("newer","older",None):
                for there in (100,300,None):
                    for recipe in ("test -f $@","cat w.txt >> $@"):
                        name=f"{kind}-{'order' if bar else 'normal'}-{'phony' if phony else 'file'}-{src}-{there}-{recipe.split()[0]}"
                        w="mirror-z" if kind=="mirror" else "w"
                        if kind=="mirror" and not phony: w="w.done"
                        body=("IMPORTS = z\n" if kind!="plain" else "")+f"all: {m}\n{m}: {t}\n\tcp $< $@\n\techo cut >> log.txt\n"
                        body+=f"{t}: {'src.txt ' if src else ''}{bar}{w}\n\t{recipe}\n\techo ran >> log.txt\n"
                        body+=(f".PHONY: {w}\n" if phony else "")+f"{w}:\n\tcat w.txt > {t}\n\techo wrote >> log.txt\n"+("" if phony else f"\tsleep 0.02\n\ttouch {w}\n")
                        s=f"=== {name}\n--- Makefile\n{body}--- w.txt age=900\nw\n"
                        if src: s+=f"--- src.txt age={200 if src=='newer' else 800}\nsrc\n"
                        if there: s+=f"--- {t} age={there}\nold\n"
                        s+=f"--- {m} age=50\nmodule\n--- {t.split('/')[0]}/.keep age=900\n\n--- {m.split('/')[0]}/.keep age=900\n\n--- runs\nall\nall ;; all\n{t} ;; all\n"
                        out.append(s)
open("ages.txt","w").write("\n".join(out))
print(len(out))
