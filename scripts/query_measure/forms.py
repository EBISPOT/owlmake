#!/usr/bin/env python3
"""List every query file of the six repositories that is a SELECT/CONSTRUCT/ASK/DESCRIBE."""
import re, sys, os
S = sys.argv[1]
owl = {'mondo':'mondo','human-phenotype-ontology':'hp','uberon':'uberon','cell-ontology':'cl','go-ontology':'go','efo':'efo'}
for r, o in owl.items():
    for l in open(f'{S}/log/q-{r}'):
        f = l.rstrip('\n'); p = f'{S}/repos/{r}/{f}'
        if not os.path.isfile(p): print('missing', p, file=sys.stderr); continue
        t = open(p, errors='replace').read()
        t = re.sub(r'<[^<>\s]*>', '<>', t); t = re.sub(r'#.*', '', t)
        t = re.sub(r'(?i)\b(prefix)\s+[^\s:]*:\s*<>|\bbase\s*<>', '', t).strip()
        w = re.match(r'[A-Za-z]*', t).group().upper()
        if w in ('SELECT','CONSTRUCT','ASK','DESCRIBE'): print(o, w, p, sep='\t')
