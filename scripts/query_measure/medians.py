import sys,collections,statistics as st
d=collections.defaultdict(list); h=collections.defaultdict(set)
for l in open(sys.argv[1]):
    c=l.rstrip('\n').split('\t')
    if len(c)==8: o,q,b,r,s,p,x,sha=c
    else: q,b,r,s,p,x,sha=c
    d[q,b].append((float(s),int(p))); h[q].add((sha,x))
for q in dict.fromkeys(k[0] for k in d):
    row=[]
    for b in ('om-dev','om-head3'): row+=[st.median(x[0] for x in d[q,b]),max(x[1] for x in d[q,b])]
    print(q,*row,'same' if len(h[q])==1 else h[q],sep='\t')
