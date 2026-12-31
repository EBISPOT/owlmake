#!/usr/bin/env python3
"""all.py BIN OUTDIR JOBS LIMIT_MB TIMEOUT [ONTOLOGY...]: run each query of queries.tsv in a process of its
own. Appends 'ontology<TAB>query<TAB>secs<TAB>peak<TAB>exit<TAB>sha of the answer' to OUTDIR/results.tsv; skips
those that are in it already, so a stopped run goes on."""
import sys, os, subprocess, hashlib
from concurrent.futures import ThreadPoolExecutor
S = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bin_, out, jobs, lim, tmo, only = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4], sys.argv[5], sys.argv[6:]
os.makedirs(out, exist_ok=True)
res = f'{out}/results.tsv'
done = {tuple(l.split('\t')[:2]) for l in open(res)} if os.path.exists(res) else set()
work = []
for l in open(f'{S}/queries.tsv'):
    o, form, p = l.rstrip('\n').split('\t')
    if only and o not in only: continue
    name = p.split('/repos/')[1].split('/', 1)[1]
    if (o, name) in done: continue
    work.append((o, form, p, name))
def one(w):
    o, form, p, name = w
    ext = 'csv' if form == 'SELECT' else 'txt' if form == 'ASK' else 'ttl'
    f = f'{out}/{o}/{name.replace("/", "__")}.{ext}'
    os.makedirs(os.path.dirname(f), exist_ok=True)
    r = subprocess.run([sys.executable, f'{S}/bin/run.py', lim, tmo, bin_, 'query', '-i', f'{S}/owl/{o}.owl', '--query', p, f],
                       capture_output=True, text=True, env={**os.environ, 'ERR': f + '.err'}).stdout.strip()
    h = hashlib.sha256(open(f, 'rb').read()).hexdigest()[:16] if os.path.exists(f) else '-'
    with open(res, 'a') as g: g.write(f'{o}\t{name}\t{r}\t{h}\n')
with ThreadPoolExecutor(jobs) as ex: list(ex.map(one, work))
