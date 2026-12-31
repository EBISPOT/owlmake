import random,sys,importlib.util,os
argv=sys.argv; seed=int(argv[1]); n=int(argv[2]); size=int(argv[3])
src=open(argv[4]).read().split("R=random.Random(int(sys.argv[1]))")[0]; g={}; exec(src,g)
P=g['P'];A=g['A'];B=g['B'];sub=g['sub'];query=g['query']; R=random.Random(seed)
FIN=['?x ?p %s','?x rdfs:label %s','?x :n %s','?x rdfs:subClassOf %s','?x rdfs:subClassOf+ %s','?x :k %s . ?x a owl:Class']
def opt(R): return 'OPTIONAL { %s }'%R.choice(A+B)
def fin(R,q):
    v=[x for x in ('?l','?n','?u','?k') if x in q]
    return R.choice(FIN)%R.choice(v or ['?s'])
def q2(R,s):
    base='?s a owl:Class '
    if s in 'ABC': return query(R,s)
    if s=='D': q=base+' '.join(opt(R) for _ in range(3)); return q+' '+fin(R,q)
    if s=='E': q=base+opt(R)+' OPTIONAL { { %s } UNION { %s } }'%(R.choice(A),R.choice(A)); return q+' '+fin(R,q)
    if s=='F': q=base+opt(R)+' '+sub(R,R.choice(['DISTINCT','REDUCED','']))+' '+opt(R); return q+' '+fin(R,q)
    if s in 'HIJ':
        c=['{ %s }'%R.choice(A+B[4:5]) for _ in range(2)]
        two={'H':'{ %s UNION %s }'%tuple(c),'I':'%s OPTIONAL %s'%(R.choice(A),c[0]),'J':'{ %s UNION %s } %s'%(c[0],c[1],R.choice(A))}[s]
        q=base+opt(R)+' OPTIONAL { %s }'%two
        return q+R.choice(['',' '+fin(R,q),' '+opt(R)+' '+fin(R,q),' '+sub(R,'DISTINCT')])
    if s=='G': q=base+opt(R)+' '+opt(R); return q+' '+sub(R,R.choice(['G','DISTINCT','REDUCED','']))
open('d.ttl','w').write(g['doc'](R,size))
for i in range(n):
    s=(argv[5] if len(argv)>5 else 'ABCDEFG')[i%(len(argv[5]) if len(argv)>5 else 7)]; open('q%03d.%s.rq'%(i,s),'w').write(P+'SELECT * { '+q2(R,s)+' }\n')
