import itertools
H='''@prefix : <http://e.org/t#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
<http://e.org/t> a owl:Ontology .
:p a owl:ObjectProperty . :d a owl:DatatypeProperty .
:A a owl:Class . :B a owl:Class . :C a owl:Class . :D a owl:Class .
:i a owl:NamedIndividual . :j a owl:NamedIndividual .
'''
n='"%d"^^xsd:nonNegativeInteger'
C={'and':'owl:intersectionOf ( :A :B )','or':'owl:unionOf ( :C :D )','not':'owl:complementOf :C','one':'owl:oneOf ( :i :j )'}
R={'some':'owl:someValuesFrom :A','all':'owl:allValuesFrom :B','val':'owl:hasValue :i','self':'owl:hasSelf true',
 'min':'owl:minCardinality '+n%2,'max':'owl:maxCardinality '+n%3,'card':'owl:cardinality '+n%4,
 'minq':'owl:minQualifiedCardinality '+n%5+' ; owl:onClass :A','maxq':'owl:maxQualifiedCardinality '+n%6+' ; owl:onClass :A','cardq':'owl:qualifiedCardinality '+n%7+' ; owl:onClass :A'}
DR={'dsome':'owl:someValuesFrom xsd:integer','dall':'owl:allValuesFrom xsd:string','dval':'owl:hasValue "x"',
 'dmin':'owl:minCardinality '+n%2,'dmax':'owl:maxCardinality '+n%3,'dcard':'owl:cardinality '+n%4,
 'dminq':'owl:minQualifiedCardinality '+n%5+' ; owl:onDataRange xsd:integer','dmaxq':'owl:maxQualifiedCardinality '+n%6+' ; owl:onDataRange xsd:integer','dcardq':'owl:qualifiedCardinality '+n%7+' ; owl:onDataRange xsd:integer'}
T={'dand':'owl:intersectionOf ( xsd:integer xsd:decimal )','dor':'owl:unionOf ( xsd:string xsd:boolean )','dnot':'owl:datatypeComplementOf xsd:string','done':'owl:oneOf ( "a" "b" )','dfac':'owl:onDatatype xsd:integer ; owl:withRestrictions ( [ xsd:minInclusive 5 ] )'}
def w(name,node,ax): open(name+'.ttl','w').write(H+ax%node)
k=0
def pairs(d): return itertools.permutations(d,2)
sub=':X a owl:Class ; rdfs:subClassOf %s .\n'; rng=':d rdfs:range %s .\n'
for a,b in pairs(C): w(f'{a}-{b}','[ a owl:Class ; '+C[a]+' ; '+C[b]+' ]',sub)
for a,b in pairs(R): w(f'{a}-{b}','[ a owl:Restriction ; owl:onProperty :p ; '+R[a]+' ; '+R[b]+' ]',sub)
for a,b in pairs(DR): w(f'{a}-{b}','[ a owl:Restriction ; owl:onProperty :d ; '+DR[a]+' ; '+DR[b]+' ]',sub)
for a in C:
  for b in R: w(f'{a}-{b}','[ a owl:Class , owl:Restriction ; owl:onProperty :p ; '+C[a]+' ; '+R[b]+' ]',sub)
for a,b in pairs(T): w(f'{a}-{b}','[ a rdfs:Datatype ; '+T[a]+' ; '+T[b]+' ]',rng)
