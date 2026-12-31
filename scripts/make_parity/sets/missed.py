"""missed.txt: a file on the way that no rule makes, or only a pattern's that lacks a file for it."""
import itertools
out=[]
lines={"intermediate":".INTERMEDIATE: n.b\n","secondary":".SECONDARY: n.b\n","bare":".SECONDARY:\n"}
rules={"none":"","lacks":"","twice":"%.a: %.z\n\tcp $< $@\n\techo $@ >> log.txt\n"}
kinds={"plain":("x.d","y.e"),"mirror":("mirror/z.owl","imports/z_import.owl"),"module":("imports/z_import.owl","y.e")}
for line,rule,kind,first,precious in itertools.product(lines,rules,kinds,(True,False),(False,True)):
    t,m=kinds[kind]; needs="n.b g.b" if first else "g.b n.b"
    # With no rule for `n.b`, the pattern is of another name.
    by="g" if rule=="none" else "%"
    body=("IMPORTS = z\n" if kind!="plain" else "")+f".PHONY: all\nall: {m}\n{m}: {t}\n\tcp $< $@\n\techo $@ >> log.txt\n"
    body+=f"{t}: {needs}\n\tcp g.b $@\n\techo $@ >> log.txt\n{by}.b: {by}.a\n\tcp $< $@\n\techo $@ >> log.txt\n"+rules[rule]+lines[line]
    body+=".PRECIOUS: %.b\n" if precious else ""
    for g,there in itertools.product((None,500,300),(None,200,400)):
        s=f"=== {line}-{rule}-{kind}-{'first' if first else 'last'}-{'precious' if precious else 'plain'}-{g}-{there}\n--- Makefile\n{body}--- g.a age=450\nga\n"
        if g: s+=f"--- g.b age={g}\nthere\n"
        if there: s+=f"--- {t} age={there}\nold\n--- {m} age=100\nold too\n"
        out.append(s+"".join(f"--- {d}/.keep age=900\n\n" for d in sorted({p.split('/')[0] for p in (t,m) if '/' in p}))+f"--- runs\nall\n{t} ;; all\n")
open("missed.txt","w").write("\n".join(out))
print(len(out))
