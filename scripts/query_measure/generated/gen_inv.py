import random,sys
R=random.Random(int(sys.argv[1])); n=int(sys.argv[2])
P='@prefix : <http://ex.org/> .\n@prefix owl: <http://www.w3.org/2002/07/owl#> .\n@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n<http://ex.org/o> a owl:Ontology .\n:p a owl:ObjectProperty . :q a owl:ObjectProperty . :C a owl:Class . :i a owl:NamedIndividual .\n'
for k in range(n):
    N=[':p',':q','_:a','_:b','_:c']; T=[]
    for _ in range(R.randint(1,3)): T.append('%s owl:inverseOf %s .'%(R.choice(N),R.choice(N)))
    for _ in range(R.randint(0,2)):
        T.append(R.choice(['%s rdfs:subPropertyOf %s .'%(R.choice(N),R.choice(N)),':C rdfs:subClassOf [ a owl:Restriction ; owl:onProperty %s ; owl:someValuesFrom :C ] .'%R.choice(N),'%s a owl:ObjectProperty .'%R.choice(N[2:]),'%s rdfs:domain :C .'%R.choice(N), '%s rdfs:label "x" .'%R.choice(N)]))
    R.shuffle(T); open('m%03d.ttl'%k,'w').write(P+'\n'.join(T)+'\n')
