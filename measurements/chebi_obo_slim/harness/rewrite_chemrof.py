import re, sys
# Rewrite owlmake 0.4.27's chemrof CURIEs the way OWLAPI's OBO writer spells the
# IRI https://w3id.org/chemrof/<local>: a local name with exactly one '_' is
# written <before>:<after>; any other is written as the full IRI. Header
# `idspace:` lines are dropped, and each run of property_value lines is
# re-sorted as the OBO writer orders clauses: by the property identifier
# (case-insensitively, then as written), then by the value.
src, dst = sys.argv[1], sys.argv[2]
pat = re.compile(r'^(property_value: )chemrof:(\S+)(.*)$')
def key(line):
    body = line[len('property_value: '):]
    ident, _, rest = body.partition(' ')
    return (ident.lower(), ident, rest.lower(), rest)
out, run = [], []
def flush():
    out.extend(sorted(run, key=key)); run.clear()
with open(src, encoding='utf-8') as f:
    for line in f:
        line = line.rstrip('\n')
        if line.startswith('idspace: '):
            continue
        m = pat.match(line)
        if m:
            local = m.group(2)
            ident = local.replace('_', ':') if local.count('_') == 1 else 'https://w3id.org/chemrof/' + local
            line = m.group(1) + ident + m.group(3)
        if line.startswith('property_value: '):
            run.append(line); continue
        flush(); out.append(line)
flush()
with open(dst, 'w', encoding='utf-8', newline='') as g:
    g.write('\n'.join(out) + '\n')
