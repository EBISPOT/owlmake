import sys,re,collections
def read(f):
    d=collections.defaultdict(list)
    for l in open(f):
        m=re.search(r'/X_(\d+)>',l)
        if m and not l.startswith(('Declaration','#')): d[int(m[1])].append(l)
    return d
a,b,n=read(sys.argv[1]),read(sys.argv[2]),int(sys.argv[3])
print(sum(a[i]==b[i] for i in range(n)),'of',n,'; two or more in the first:',sum(len(a[i])>1 for i in range(n)))
