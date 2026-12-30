import random
random.seed(41)
out=[]
E='\techo "made $@ from $^" >> runs.txt\n\tcat $^ > $@ 2>/dev/null || touch $@\n'
for n in range(260):
    lines=[]
    chain=random.random()<.7
    st=[]
    for f in ("f.y","f.z","g.y"):
        r=random.random()
        if r<.55: st.append(f".INTERMEDIATE: {f}")
        elif r<.65: st.append(f".SECONDARY: {f}")
        elif r<.72: st.append(f".PRECIOUS: {f}")
    goal=random.choice(["m.t","m.t k.t","f.t","f.t m.t"])
    mk=f"all: {goal}\n"
    ne=lambda: " ".join(random.sample(["f.y","f.z","g","g.y","h"],random.randint(1,3)))
    mk+=f"m.t: {ne()}\n"+E+f"k.t: {ne()}\n"+E+random.choice(["%.t: %.z\n","f.t: f.z g\n","%.t: %.y\n"])+E
    mk+=random.choice(["%.z: %.y\n","f.z: f.y\n","%.z: %.y h\n"])+E+random.choice(["%.y: %.x\n","f.y: f.x\n"])+E
    if "f.y: f.x\n" in mk: mk+="g.y: g.x\n"+E
    mk+="g: g.x\n"+E+"h:\n\techo made h >> runs.txt\n\ttouch h\n"
    random.shuffle(st); mk=mk.replace("m.t: ","\n".join(st)+("\n" if st else "")+"m.t: ",1)
    fs=[("f.x",900),("g.x",900)]
    for f in ("f.y","f.z","g.y","g","m.t","f.t","h"):
        if random.random()<.45: fs.append((f,random.choice([1000,850,800,600])))
    out.append(f"=== i{n}_\n--- Makefile\n{mk}"+"".join(f"--- {f} age={a}\n{f}\n" for f,a in fs)+"--- runs\nall\n-B all\nall ;; -B all\n-B all ;; all\n-W f.x all\n-B f.z\n-k all\n")
open("int.txt","w").write("".join(out))
