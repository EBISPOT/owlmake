import random
H='''<?xml version="1.0"?>
<rdf:RDF xmlns="http://e.org/t#" xml:base="http://e.org/t" xmlns:owl="http://www.w3.org/2002/07/owl#" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#" xmlns:xsd="http://www.w3.org/2001/XMLSchema#">
<owl:Ontology rdf:about="http://e.org/t"/>
<owl:ObjectProperty rdf:about="http://e.org/t#p"/><owl:ObjectProperty rdf:about="http://e.org/t#q"/><owl:DatatypeProperty rdf:about="http://e.org/t#d"/>
'''+''.join(f'<owl:Class rdf:about="http://e.org/t#{c}"/>' for c in 'ABCDEF')+''.join(f'<owl:NamedIndividual rdf:about="http://e.org/t#{c}"/>' for c in 'ijk')+'\n'
r=random.Random(5)
def cls(d=0):
    if d>1 or r.random()<.6: return f'<rdf:Description rdf:about="http://e.org/t#{r.choice("ABCDEF")}"/>'
    return node(d+1)
def lst(d,n,f): return ''.join(f(d) for _ in range(n))
def ind(d=0): return f'<rdf:Description rdf:about="http://e.org/t#{r.choice("ijk")}"/>'
N='rdf:datatype="http://www.w3.org/2001/XMLSchema#nonNegativeInteger"'
def form(d,k):
    if k in('intersectionOf','unionOf'): return f'<owl:{k} rdf:parseType="Collection">{lst(d,2,cls)}</owl:{k}>'
    if k=='oneOf': return f'<owl:oneOf rdf:parseType="Collection">{lst(d,2,ind)}</owl:oneOf>'
    if k=='complementOf': return f'<owl:complementOf>{cls(d)}</owl:complementOf>'
    if k in('someValuesFrom','allValuesFrom'): return f'<owl:{k}>{cls(d)}</owl:{k}>'
    if k=='hasValue': return f'<owl:hasValue rdf:resource="http://e.org/t#{r.choice("ijk")}"/>'
B=['intersectionOf','unionOf','oneOf','complementOf']; R=['someValuesFrom','allValuesFrom','hasValue']
def node(d,n=None):
    n=n or r.choice([1,1,1,2])
    b=r.random()<.5; ks=[r.choice(B if b else R) for _ in range(n)]
    if b: return '<owl:Class>'+''.join(form(d,k) for k in ks)+'</owl:Class>'
    ps=['<owl:onProperty rdf:resource="http://e.org/t#%s"/>'%r.choice('pq') for _ in range(r.choice([1,1,1,2]))]
    xs=ps+[form(d,k) for k in ks]; r.shuffle(xs)
    return '<owl:Restriction>'+''.join(xs)+'</owl:Restriction>'
for i in range(150):
    b=''.join(f'<owl:Class rdf:about="http://e.org/t#X{j}"><rdfs:subClassOf>{node(0,r.choice([1,2,2,3]))}</rdfs:subClassOf></owl:Class>\n' for j in range(3))
    open(f'd{i:03}.owl','w').write(H+b+'</rdf:RDF>\n')
