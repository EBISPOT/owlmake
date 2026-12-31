import random, sys
seed, n = int(sys.argv[1]), int(sys.argv[2]); R = random.Random(seed)
NS='http://ex.org/'; XS='http://www.w3.org/2001/XMLSchema#'
stm=[]
for i in range(n):
    kind=R.choice(['aa','sub','sub','aa'])
    k=R.randint(1,4); anns=[]
    while len(anns)<k:
        a=(R.choice('xy'),R.choice(['A:1','B:1','C:1','a b','z']))
        if a not in anns: anns.append(a)
    for _ in range(R.randint(2,3)):
        s=list(anns); R.shuffle(s)
        stm.append((i,kind,[(p,v,R.random()<.5) for p,v in s]))
ofn=['Prefix(:=<%s>)'%NS,'Prefix(xsd:=<%s>)'%XS,'Ontology(<%so>'%NS]
owx=['<?xml version="1.0"?>','<Ontology xmlns="http://www.w3.org/2002/07/owl#" xml:base="%so" ontologyIRI="%so">'%(NS,NS)]
omn=['Prefix: : <%s>'%NS,'Prefix: xsd: <%s>'%XS,'Ontology: <%so>'%NS]
for p in 'xyv':
    ofn.append('Declaration(AnnotationProperty(:%s))'%p); owx.append('<Declaration><AnnotationProperty IRI="%s%s"/></Declaration>'%(NS,p)); omn.append('AnnotationProperty: '+p)
ofn.append('Declaration(Class(:S))'); owx.append('<Declaration><Class IRI="%sS"/></Declaration>'%NS); omn.append('Class: S')
for i in range(n):
    ofn.append('Declaration(Class(:X_%d))'%i); owx.append('<Declaration><Class IRI="%sX_%d"/></Declaration>'%(NS,i)); omn.append('Class: X_%d'%i)
for i,kind,anns in stm:
    a=' '.join('Annotation(:%s "%s"%s)'%(p,v,'^^xsd:string' if t else '') for p,v,t in anns)
    b=''.join('<Annotation><AnnotationProperty IRI="%s%s"/><Literal%s>%s</Literal></Annotation>'%(NS,p,' datatypeIRI="%sstring"'%XS if t else '',v) for p,v,t in anns)
    c=', '.join('%s "%s"%s'%(p,v,'^^xsd:string' if t else '') for p,v,t in anns)
    if kind=='aa':
        ofn.append('AnnotationAssertion(%s :v :X_%d "one")'%(a,i)); owx.append('<AnnotationAssertion>%s<AnnotationProperty IRI="%sv"/><IRI>%sX_%d</IRI><Literal>one</Literal></AnnotationAssertion>'%(b,NS,NS,i))
        omn.append('Class: X_%d\n  Annotations: Annotations: %s v "one"'%(i,c))
    else:
        ofn.append('SubClassOf(%s :X_%d :S)'%(a,i)); owx.append('<SubClassOf>%s<Class IRI="%sX_%d"/><Class IRI="%sS"/></SubClassOf>'%(b,NS,i,NS))
        omn.append('Class: X_%d\n  SubClassOf: Annotations: %s S'%(i,c))
open('g%d.ofn'%seed,'w').write('\n'.join(ofn)+'\n)\n'); open('g%d.owx'%seed,'w').write('\n'.join(owx)+'\n</Ontology>\n'); open('g%d.omn'%seed,'w').write('\n'.join(omn)+'\n')
