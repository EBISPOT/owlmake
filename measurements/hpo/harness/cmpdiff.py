# cmpdiff.py KIND OURS THEIRS: compare two runoak diff reports in whichever order
import sys,re
k,a,b=sys.argv[1:]
def parts(p):
    t=open(p,encoding='utf-8',newline='').read()
    if k=='yaml': return sorted(c.split('\n',1)[1] for c in t.split('\n---\n')) if t else []
    if k=='kgcl': return sorted(t.splitlines(True))
    if k=='md':
        out=[]
        for s in re.findall(r'<details>.*?</details>\n\n',t,re.S):
            h,r=s.split('----|\n',1); r,e=r.rsplit('\n\n</details>',1)
            out+= [h]+[h.split('\n')[1]+r1 for r1 in r.split('\n')]+[e]
        assert ''.join(re.findall(r'<details>.*?</details>\n\n',t,re.S))==t
        return sorted(out)
    if k=='csv':
        L=t.split('\r\n'); f=L[0].split('\t')
        return [sorted(f)]+sorted(sorted(z for z in zip(f,l.split('\t')) if z[1]) for l in L[1:])
A,B=parts(a),parts(b)
from collections import Counter
c1=Counter(map(repr,A)); c2=Counter(map(repr,B)); d1=c1-c2; d2=c2-c1
print(k,len(A),len(B),'same' if A==B else f'only ours {sum(d1.values())}, only theirs {sum(d2.values())}')
for d,n in((d1,'ours'),(d2,'theirs')):
    for x in list(d)[:4]: print(' ',n,x[:400])
