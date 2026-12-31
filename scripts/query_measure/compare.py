#!/usr/bin/env python3
"""compare.py BEFORE AFTER: per ontology, time and peak before and after; then the queries whose answer differs"""
import sys,collections,os
S=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def load(d):
    r={}
    for l in open(f'{S}/out/{d}/results.tsv'):
        c=l.rstrip('\n').split('\t'); r[(c[0],c[1])]=c[2:]
    return r
a,b=load(sys.argv[1]),load(sys.argv[2])
def fl(x):
    try: return float(x)
    except: return None
o=collections.defaultdict(lambda:[0,0,0,0,0,0,0])
for k,v in a.items():
    if k not in b: continue
    w=b[k]; t=o[k[0]]; t[0]+=1; t[1]+=fl(v[0]) or 0; t[2]+=fl(w[0]) or 0; t[3]=max(t[3],fl(v[1]) or 0); t[4]=max(t[4],fl(w[1]) or 0); t[5]+=v[2]!='0'; t[6]+=w[2]!='0'
print('ontology n s_before s_after max_before max_after fail_before fail_after')
for k,t in sorted(o.items()): print(k,*[round(x) for x in t])
print('missing',len(set(a)-set(b)))
d=[k for k in a if k in b and (a[k][-1]!=b[k][-1] or a[k][2]!=b[k][2])]
print('differ',len(d))
for k in d: print(*k,a[k],b[k])
if len(sys.argv)>3:
    key=int(sys.argv[3]); r=sorted((k for k in a if k in b),key=lambda k:-(fl(a[k][key]) or 0))[:int(sys.argv[4])]
    for k in r: print(*k,a[k][:3],b[k][:3])
