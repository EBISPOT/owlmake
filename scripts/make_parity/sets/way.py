# genway.py — files on the way: two switches, .INTERMEDIATE from a wildcard, .DELETE_ON_ERROR, -B, files that are there
import itertools,random
random.seed(1071)
out=[]
E='\techo "made $@ from $^" >> runs.txt\n\tcat $^ > $@ 2>/dev/null || touch $@\n'
def case(name,mk,files,runs): out.append(f"=== {name}\n--- Makefile\n{mk}"+"".join(f"--- {f} age={a}\n{f}\n" for f,a in files)+"--- runs\n"+"\n".join(runs)+"\n")
# 1 two and three switches
stm=[".PRECIOUS: f.y",".PRECIOUS: %.y",".SECONDARY: f.y","other: f.y",".INTERMEDIATE: f.y",".SECONDARY:",".PRECIOUS: g.y"]
H="IMP = true\nMIR = true\nPAT = true\nall: m n\nm: f.y\n\tcat $^ > $@\n\techo made $@ >> runs.txt\nn: n.y\n\tcat $^ > $@\n".replace("m: f.y","m.t: f.y").replace("n: n.y","n.t: n.y").replace("all: m n","all: m.t n.t")
P="%.t: %.y\n"+E+"%.y: %.x\n"+E
K=0
for (a,b) in itertools.product(stm,stm):
    for form in ("side","nest","pat3"):
        K+=1
        base="IMP = true\nMIR = true\nPAT = true\nall: f.t n.t\n"
        if form=="side": c=f"ifeq ($(IMP),true)\n{a}\nendif\nifeq ($(MIR),true)\n{b}\nendif\n"
        elif form=="nest": c=f"ifeq ($(IMP),true)\n{a}\nelse\nifeq ($(MIR),true)\n{b}\nendif\nendif\n"
        else:
            if random.random()<.6: continue
            c=f"ifeq ($(IMP),true)\n{a}\nendif\nifeq ($(MIR),true)\n{b}\nendif\nifeq ($(PAT),true)\n{random.choice(stm)}\nendif\n"
        runs=["all","IMP=false all","MIR=false all","IMP=false MIR=false all"]+(["IMP=false MIR=false PAT=false all","PAT=false all","PAT=false MIR=false all","PAT=false IMP=false all"] if form=="pat3" else [])
        case(f"sw{K}_{form}",base+c+P,[("f.x",900),("n.x",900)],runs)
# 2 from a wildcard
for i,(l,extra) in enumerate(itertools.product([".INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))",".INTERMEDIATE: $(wildcard *.x:.x=.y)",".SECONDARY: $(patsubst %.x,%.y,$(wildcard *.x))",".PRECIOUS: $(patsubst %.x,%.y,$(wildcard *.x))",".INTERMEDIATE: $(patsubst %.x,%.y,$(filter-out n.x,$(wildcard *.x)))"],["",".PRECIOUS: f.y\n",".SECONDARY: f.y\n","n.t: f.y\n"])):
    case(f"wild{i}_","all: f.t n.t\n"+"f.t: f.y\n"+l+"\n"+extra+P,[("f.x",900),("n.x",900)],["all","f.t","all ;; all","-B all","all ;; sh touch f.x ;; all"])
for i,(l,other,extra) in enumerate(itertools.product([".INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard *.x))",".INTERMEDIATE: f.y $(patsubst %.x,%.y,$(wildcard g*.x))",".PRECIOUS: $(patsubst %.x,%.y,$(wildcard *.x))"],["","else\n.INTERMEDIATE: f.y\n","else\n.SECONDARY: f.y\n"],["","ifeq ($(MIR),true)\n.PRECIOUS: f.y\nendif\n","ifeq ($(MIR),true)\n.INTERMEDIATE: $(patsubst %.x,%.y,$(wildcard f*.x))\nendif\n",".INTERMEDIATE: g.y\n"])):
    case(f"wildsw{i}_","IMP = true\nMIR = true\nall: f.t n.t g.t\nf.t: f.y\ng.t: g.y\nifeq ($(IMP),true)\n"+l+"\n"+other+"endif\n"+extra+P,[("f.x",900),("n.x",900),("g.x",900)],["all","IMP=false all","MIR=false all","IMP=false MIR=false all"])
# 3 delete on error
for i,(a,b) in enumerate(itertools.product([".PRECIOUS: x.t",".PRECIOUS: %.t",".PRECIOUS: y.t"],[None,".PRECIOUS: x.t",".PRECIOUS: %.t"])):
    for form in ("in","else"):
        c=f"ifeq ($(IMP),true)\n{a}\n"+("else\n.PRECIOUS: x.t\n" if form=="else" else "")+"endif\n"+(f"ifeq ($(MIR),true)\n{b}\nendif\n" if b else "MIRX = 1\n")
        for r,rule in (("own","x.t: f.x\n\techo half > $@\n\tfalse\n"),("pat","%.t: f.x\n\techo half > $@\n\tfalse\n")):
            case(f"del{i}_{form}{r}","IMP = true\nMIR = true\nall: x.t\n.DELETE_ON_ERROR:\n"+c+rule,[("f.x",900)],["all","IMP=false all","MIR=false all","IMP=false MIR=false all","-k IMP=false all"])
# 4 there already, under -B and not
for i,(sp,there,extra,own) in enumerate(itertools.product([".INTERMEDIATE: f.y",".SECONDARY: f.y",".PRECIOUS: f.y","#"],[None,"old","new"],["g","g h.y",""],["pat","own"])):
    mk=f"all: m.t\n{sp}\nm.t: f.y {extra}\n"+E+(f"f.y: f.x\n"+E if own=="own" else "%.y: %.x\n"+E)+("h.y: h.x\n"+E if own=="own" else "")+"g: g.x\n"+E
    fs=[("f.x",900),("g.x",900),("h.x",900)]
    if there=="old": fs+=[("f.y",1000)]
    if there=="new": fs+=[("f.y",800)]
    case(f"there{i}_{there}{own}",mk,fs,["all","-B all","all ;; all","-B all ;; all","-W f.x all","-B f.y","f.y","-W g.x all"])
for i,(t,mt) in enumerate(itertools.product(["old","new"],[850,700,1200])):
    mk="all: m.t\n.INTERMEDIATE: f.y\nm.t: f.y g\n"+E+"%.y: %.x\n"+E+"g: g.x\n"+E
    case(f"dated{i}_",mk,[("f.x",900),("g.x",900),("g",850),("f.y",1000 if t=="old" else 800),("m.t",mt)],["all","-B all","-W f.x all","-W g all","all ;; all"])
open("way.txt","w").write("".join(out)); print(len(out))
