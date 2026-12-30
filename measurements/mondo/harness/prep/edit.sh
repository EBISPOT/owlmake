# a curator adds a term, gives another a synonym and obsoletes nothing
python3 - <<'P'
p='mondo-edit.obo'; s=open(p,encoding='utf-8').read()
new='''[Term]
id: MONDO:0799999
name: measured acquired poisoning
def: "A poisoning made up to measure a build." [https://orcid.org/0000-0002-6601-2165]
synonym: "build poisoning" EXACT [https://orcid.org/0000-0002-6601-2165]
is_a: MONDO:0029000 {source="https://orcid.org/0000-0002-6601-2165"} ! poisoning

'''
i=s.index('[Typedef]'); s=s[:i]+new+s[i:]
s=s.replace('synonym: "diseases and disorders" EXACT [NCIT:C2991]\n','synonym: "diseases and disorders" EXACT [NCIT:C2991]\nsynonym: "measured disorders" RELATED [https://orcid.org/0000-0002-6601-2165]\n',1)
open(p,'w',encoding='utf-8').write(s)
P
