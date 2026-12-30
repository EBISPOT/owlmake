# compares two pretty Turtle files as multisets of blocks, with the objects of a list in any order and shared blank nodes by no name
import sys,hashlib,collections,re
def blocks(p):
    b=[]
    for l in open(p,encoding="utf-8"):
        if l=="\n":
            if b: yield b; b=[]
        else: b.append(l.rstrip("\n"))
    if b: yield b
def norm(b):
    out=[]
    for l in b:
        l=re.sub(r"_:b\d+","_:b",l); end=""
        m=re.match(r"(.*?)( [;.])?$",l); l,end=m.group(1),m.group(2) or ""
        if " , " in l: m=re.match(r"(\s*\S+\s+)(.*)$",l); l=m.group(1)+" , ".join(sorted(m.group(2).split(" , ")))
        out.append(l+end)
    return "\n".join(out)
def count(p):
    c=collections.Counter()
    for b in blocks(p): c[hashlib.blake2b(norm(b).encode(),digest_size=8).digest()]+=1
    return c
a,b=count(sys.argv[1]),count(sys.argv[2])
print("blocks",sum(a.values()),sum(b.values()),"only a",sum((a-b).values()),"only b",sum((b-a).values()))
