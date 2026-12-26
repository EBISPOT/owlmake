# which operand's order ROBOT and om keep, per rule
import re,sys
def rules(f):
    out=[]
    for l in open(f):
        if not l.startswith('DLSafeRule'): continue
        l=re.sub(r':([ABCpq])\b',r'<http://e.org/s#\1>',l.replace('http:','HTTP;')).replace('HTTP;','http:')
        b,h=l.split('Head(',1)
        at=lambda s: tuple(re.findall(r'(?:Class|ObjectProperty)Atom\([^()]*(?:\([^()]*\)[^()]*)*\)',s))
        out.append((at(b),at(h)))
    return out
x,b=sys.argv[1:3]
for k in range(16):
    A,B=rules(f'k{k}a.ofn'),rules(f'k{k}b.ofn')
    for m in('imp','two'):
        def show(f):
            r=[]
            for q in rules(f):
                n=[i for i,a in enumerate(A) if set(a[0])==set(q[0]) and a[1]==q[1]]
                r.append(f'{n[0] if n else "?"}'+('a' if q in A else '')+('b' if q in B else ''))
            return ' '.join(r)
        print(k,m,'R',show(f'w.{x}.{k}.{m}.r1.ofn'),'| O',show(f'w.{x}.{k}.{m}.{b}.ofn'))
