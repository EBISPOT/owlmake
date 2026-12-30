import random
random.seed(1070)
out=[]
for k in range(150):
    lines=["all: "+" ".join(random.sample(["a1","a2","b1","b2","p.g","p.h","q.g","q.h"],random.randint(3,6))),"\techo all >> log"]
    nm=random.random()<.5
    ph=random.random()<.3
    # one grouped pair, maybe a second made from it
    r1="\techo \"run "+("$@ [$^]" if nm else "a")+"\" >> log\n\ttouch "+random.choice(["a1 a2","a1 a2","$@" if nm else "a1"])
    lines+=["a1 a2 &: src"+random.choice([""," x1"," | x1"]),r1]
    if random.random()<.5: lines+=["a2: "+random.choice(["x2","| x2","x2 src"])]
    if random.random()<.3: lines+=["a1: x3"]
    nm2=random.random()<.5
    lines+=["b1 b2 &: "+random.choice(["a1","a2","a1 a2","src"]),"\techo \"run "+("$@" if nm2 else "b")+"\" >> log\n\ttouch b1 b2"]
    lines+=["%.g %.h: %.s"+random.choice([""," a2"," b1"]),"\techo \"pat $@\" >> log\n\ttouch "+random.choice(["$*.g $*.h","$*.g $*.h","$@"])]
    lines+=["x1 x2 x3:","\techo make $@ >> log\n\ttouch $@"]
    runs=["all","-B all","a1","a2","b2","p.h p.g","a2 a1","all ;; all","all ;; sh rm -f a2 p.g ;; all","all ;; sh rm -f a1 b2 ;; a2 b1","all ;; sh touch src ;; b2","all ;; sh touch -d '1 hour ago' a1 p.h ;; all"]
    out.append(f"=== g{k}\n--- Makefile\n"+"\n".join(lines)+"\n--- src\ns\n--- p.s\np\n--- q.s\nq\n--- runs\n"+"\n".join(runs)+"\n")
open("grp.txt","w").write("".join(out))
