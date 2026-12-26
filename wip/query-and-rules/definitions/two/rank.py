import glob,re,os
pat=re.compile(r'^(SubClassOf\(:X|DataPropertyRange)')
def ax(f): return ' '.join(l.strip() for l in open(f) if pat.match(l))
K={'and':'ObjectIntersectionOf','or':'ObjectUnionOf','not':'ObjectComplementOf','one':'ObjectOneOf','some':'ObjectSomeValuesFrom','all':'ObjectAllValuesFrom','val':'ObjectHasValue','self':'ObjectHasSelf','min':'ObjectMinCardinality(2','max':'ObjectMaxCardinality(3','card':'ObjectExactCardinality(4','minq':'ObjectMinCardinality(5','maxq':'ObjectMaxCardinality(6','cardq':'ObjectExactCardinality(7'}
K.update({'d'+k:v.replace('Object','Data') for k,v in K.items() if k not in('and','or','not','one','self')})
K.update({'dand':'DataIntersectionOf','dor':'DataUnionOf','dnot':'DataComplementOf','done':'DataOneOf','dfac':'DatatypeRestriction'})
fam=[['and','or','not','one','some','all','val','self','minq','maxq','cardq','min','max','card'],['dsome','dall','dval','dminq','dmaxq','dcardq','dmin','dmax','dcard'],['dand','dor','dnot','done','dfac']]
for F in fam:
    for a in F:
        row=[]
        for b in F:
            if a==b: continue
            if not os.path.exists(f'{a}-{b}.r.ofn'): continue
            t=ax(f'{a}-{b}.r.ofn'); w=a if K[a] in t else b if K[b] in t else '??'+t
            row.append(f'{b}:{"1st" if w==a else "2nd" if w==b else w}')
        print(a,' '.join(row))
