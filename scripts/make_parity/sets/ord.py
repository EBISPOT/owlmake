# genord.py — order in which prerequisites are made: several lines, order-only among them, patterns, groups, double colons, second expansion
import random
random.seed(1107)
out=[]
LOG="\t@echo \"$@ : $^ : $| : $<\" >> runs.txt\n\t@touch $@\n"
for n in range(220):
    kind=random.choice(["one","one","pat","pat","grp","dbl","sec","stat","var"])
    names=["s1","s2","s3","s4","x1","x2","x3","x4"]
    def need(k=None):
        a=random.sample(names,random.randint(0,3)); b=random.sample(names,random.randint(0,2)) if random.random()<.6 else []
        return " ".join(a)+(" | "+" ".join(b) if b else "")
    mk="all: t.zz\n"+("\techo end >> runs.txt\n" if random.random()<.3 else "")
    if kind=="one":
        lines=[f"t.zz: {need()}\n" for _ in range(random.randint(1,3))]; i=random.randrange(len(lines)+1); lines.insert(i,f"t.zz: {need()}\n"+LOG); mk+="".join(lines)
    elif kind=="pat":
        lines=[f"t.zz: {need()}\n" for _ in range(random.randint(0,3))]; lines.insert(random.randrange(len(lines)+1),f"%.zz: {random.choice(['%.qq ',''])}{need()}\n"+LOG); mk+="".join(lines)
    elif kind=="grp":
        lines=[f"t.zz: {need()}\n",f"u.zz: {need()}\n"]; lines.insert(random.randrange(3),f"t.zz u.zz &: {need()}\n\t@echo \"$@ : $^ : $|\" >> runs.txt\n\t@touch t.zz u.zz\n"); mk+="".join(lines)
    elif kind=="dbl":
        mk+=f"t.zz:: {need()}\n"+LOG+f"t.zz:: {need()}\n"+LOG
    elif kind=="sec":
        mk+=".SECONDEXPANSION:\n"+f"t.zz: {need()} $$(L_$$*) \nL_ = s4 x4\nt.zz: {need()}\n"+LOG
    elif kind=="stat":
        mk+=f"t.zz w.zz: %.zz: {need()}\n"+LOG+f"t.zz: {need()}\n"
    else:
        mk+=f"A = {need()}\nB = {need()}\nt.zz: $(A)\nt.zz: $(B)\n"+LOG
    if random.random()<.5: mk+="s1: | x3\ns2: x4 | s3\n"
    mk+="s1 s2 s3 s4 x1 x2 x3 x4 t.qq u.qq:\n\t@echo make $@ >> runs.txt\n\t@touch $@\n"
    there=random.sample(names,random.randint(0,3))
    out.append(f"=== r{n}_{kind}\n--- Makefile\n{mk}"+"".join(f"--- {f} age={random.choice([200,900])}\n{f}\n" for f in there)+("--- t.zz age=500\nold\n" if random.random()<.5 else "")+"--- runs\nall\nt.zz\n-B t.zz\nall ;; all\n-W s1 t.zz\n")
open("ord.txt","w").write("".join(out))
