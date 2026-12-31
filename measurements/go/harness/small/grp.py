import json,collections,sys
d=json.load(open(sys.argv[1])); c=collections.defaultdict(collections.Counter)
for k,v in d.items():
    p=k.split(' | ')[0].split('/'); c[v[0]][tuple(p[int(i)] for i in sys.argv[2].split(','))]+=1
for w in c:
    if w not in('same','fails'): print(w, '; '.join(f"{'/'.join(a)} {n}" for a,n in sorted(c[w].items())))
