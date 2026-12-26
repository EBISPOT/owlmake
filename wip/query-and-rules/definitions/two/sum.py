import glob,re,sys,os
x=sys.argv[1]; pat=re.compile(r'^(SubClassOf\(:X|DataPropertyRange)')
def ax(f):
    return ' '.join(l.strip() for l in open(f) if pat.match(l)) if os.path.exists(f) else 'NOFILE'
same=0
for f in sorted(glob.glob('*.ttl')):
    k=f[:-4]; r=ax(k+'.r.ofn'); o=ax(k+'.'+x+'.ofn')
    if open(k+'.r.ofn').read()==(open(k+'.'+x+'.ofn').read() if os.path.exists(k+'.'+x+'.ofn') else ''): same+=1; continue
    print(k,'| R',r or 'NONE','| O',o or 'NONE')
print('same',same)
