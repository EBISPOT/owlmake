import subprocess,sys,os,re
S='${S:?the scratch folder}'
def med(f): return [l.split('\t') for l in subprocess.run([sys.executable,f'{S}/bin/medians.py',f'{S}/out/{f}'],capture_output=True,text=True).stdout.splitlines()]
g=lambda p:f'{int(p):,}'
name={'construct-indirect-subclass-of.sparql':'MONDO `construct-indirect-subclass-of.sparql`','rare_subset_analysis.sparql':'MONDO `rare_subset_analysis.sparql`','all-properties.sparql':'MONDO `all-properties.sparql`','named-graphs.sparql':'MONDO `named-graphs.sparql`','gwas_trait.ru':'EFO `gwas_trait.ru`','construct_slim.sparql':'EFO `construct_slim.sparql`'}
t='| Query | Dev, s | Head, s | Dev, MiB | Head, MiB | Bytes |\n|---|---:|---:|---:|---:|---|\n'
for q,a,b,c,d,e in med('timed.tsv'):
    assert e=='same'; t+=f'| {name[q]} | {a} | {c} | {g(b)} | {g(d)} | the same |\n'
t+='\nMedians of three runs, the two binaries turn about on an otherwise idle machine, and the largest peak of the three. Reading `mondo.owl` alone takes 13 s and 2,066 MiB of each.'
r='| Ontology | Dev, s | Head, s | Dev, MiB | Head, MiB |\n|---|---:|---:|---:|---:|\n'
rows=med('reports.tsv'); A=B=0
assert all(x[5]=='same' for x in rows)
big=[x for x in rows if float(x[1])>=2]; small=[x for x in rows if float(x[1])<2]
for q,a,b,c,d,e in sorted(big,key=lambda x:-float(x[1])): r+=f'| {q} | {a} | {c} | {g(b)} | {g(d)} |\n'
sm=lambda i:sum(float(x[i]) for x in small)
r+=f'| {len(small)} others: {", ".join(x[0] for x in small)} | {sm(1):.1f} | {sm(3):.1f} | {g(max(int(x[2]) for x in small))} at most | {g(max(int(x[4]) for x in small))} at most |\n'
r+=f'| **All {len(rows)}** | **{sum(float(x[1]) for x in rows):.1f}** | **{sum(float(x[3]) for x in rows):.1f}** | | |\n'
r+=f'\nEvery report has the same bytes with both binaries, in every run.'
s=open(f'{S}/pr.tmpl.md').read()
part=lambda n:open(f'{S}/pr.{n}.md').read().rstrip('\n')
s=s.replace('@@T1215@@',t).replace('@@TREP@@',r).replace('over 24 released ontologies',f'over {len(rows)} released ontologies')
for n in ('TALL','FIT','STATE','SQUASH'): s=s.replace(f'@@{n}@@',part(n))
assert '@@' not in s
open(f'{S}/pr.body.md','w').write(s)
