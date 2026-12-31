#!/usr/bin/env python3
"""reports.py OUT RUNS BIN...: `report` with the default profile over rep/*.owl, the binaries turn about; one line a run"""
import sys,os,subprocess,hashlib,glob
S=os.path.dirname(os.path.dirname(os.path.abspath(__file__))); out,runs,bins=sys.argv[1],int(sys.argv[2]),sys.argv[3:]
only=os.environ.get('ONLY','').split()
os.makedirs(out,exist_ok=True)
for f in sorted(glob.glob(f'{S}/rep/*.owl'),key=os.path.getsize):
    n=os.path.basename(f)[:-4]
    if only and n not in only: continue
    for r in range(runs):
        for b in bins:
            t=f'{out}/{n}.{b}.tsv'
            x=subprocess.run([sys.executable,f'{S}/bin/run.py','9000','600',f'{S}/bin/{b}','report','-i',f,'--fail-on','none','-o',t],capture_output=True,text=True).stdout.strip()
            print(n,b,r,x,hashlib.sha256(open(t,'rb').read()).hexdigest()[:12] if os.path.exists(t) else '-',sep='\t',flush=True)
