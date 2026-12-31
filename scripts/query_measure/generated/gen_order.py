import random,sys
P='PREFIX : <http://example.org/>\nPREFIX owl: <http://www.w3.org/2002/07/owl#>\nPREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n'
def doc(R,n):
    t=['@prefix : <http://example.org/> .','@prefix owl: <http://www.w3.org/2002/07/owl#> .','@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .','<http://example.org/o> a owl:Ontology .',':n a owl:AnnotationProperty . :k a owl:AnnotationProperty . :m a owl:AnnotationProperty .']
    for i in range(n):
        t.append(':c%d a owl:Class .'%i)
        if R.random()<.6: t.append(':c%d :n "n%d" .'%(i,R.randrange(5)))
        if R.random()<.3: t.append(':c%d :n "n%d" .'%(i,R.randrange(8)))
        if R.random()<.7: t.append(':c%d rdfs:label "l%d" .'%(i,R.randrange(6)))
        if R.random()<.5: t.append(':c%d :k "k%d" .'%(i,R.randrange(4)))
        if i and R.random()<.7: t.append(':c%d rdfs:subClassOf :c%d .'%(i,R.randrange(i)))
        if i and R.random()<.2: t.append(':c%d rdfs:subClassOf :c%d .'%(i,R.randrange(i)))
    return '\n'.join(t)+'\n'
A=['?s :n ?n','?s rdfs:label ?l','?s :k ?k','?s rdfs:subClassOf ?u','?s rdfs:subClassOf+ ?u','?s rdfs:label ?l . ?s :k ?k','?s rdfs:subClassOf ?u . ?u :n ?n']
B=['?w rdfs:label ?l FILTER(?w != ?s)','?w :n ?n FILTER(?w != ?s)','?w rdfs:label ?l','?w :n ?n','?s :k ?l','?w rdfs:subClassOf ?u']
Q=['?m :n ?n','?m rdfs:label ?l','?m rdfs:subClassOf ?u','?m :k ?k']
def sub(R,kind):
    b=R.choice(Q); v=b.split()[-1]
    if kind=='G': return '{ SELECT ?u (COUNT(?q) AS ?c) { ?q rdfs:subClassOf ?u } GROUP BY ?u }'
    return '{ SELECT %s %s { %s } }'%(kind,v,b)
def query(R,shape):
    if shape=='A': return '?s a owl:Class OPTIONAL { %s } OPTIONAL { %s }'%(R.choice(A[:5]),sub(R,R.choice(['REDUCED','DISTINCT',''])))
    if shape=='B': return '?s a owl:Class OPTIONAL { %s } %s %s'%(R.choice(A[3:5]),sub(R,R.choice(['DISTINCT','REDUCED'])),sub(R,'G'))
    a,b=R.choice([(A[5],B[0]),(A[1],B[0]),(A[5],B[2]),(A[5],B[4]),(A[0],B[1]),(A[6],B[1]),(A[3],B[5])]); v=[x for x in ('?l','?n','?u') if x in a and x in b][0]
    return '?s a owl:Class OPTIONAL { %s } OPTIONAL { %s } %s'%(a,b,R.choice(['?x ?p '+v,'?x rdfs:label '+v,'?x :n '+v,'?x rdfs:subClassOf '+v]))
R=random.Random(int(sys.argv[1])); n=int(sys.argv[2])
open('d.ttl','w').write(doc(R,14))
for i in range(n):
    s='ABC'[i%3]; open('q%03d.%s.rq'%(i,s),'w').write(P+'SELECT * { '+query(R,s)+' }\n')
