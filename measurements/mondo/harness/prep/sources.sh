# small source files in place of the downloads that are gone, and the file the Orphanet build takes from the folder above
mkdir -p tmp
cat > sources/orphanet/ordo_orphanet.owl <<'X'
Prefix(:=<http://www.orpha.net/ORDO/Orphanet_>)
Prefix(owl:=<http://www.w3.org/2002/07/owl#>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Prefix(obo:=<http://purl.obolibrary.org/obo/>)
Prefix(efo:=<http://www.ebi.ac.uk/efo/>)
Prefix(oio:=<http://www.geneontology.org/formats/oboInOwl#>)
Ontology(<http://www.orpha.net/ontology/orphanet.owl>
Declaration(Class(:C001)) Declaration(Class(:C010)) Declaration(Class(:100)) Declaration(Class(:200)) Declaration(Class(:300)) Declaration(Class(:400)) Declaration(Class(:900))
Declaration(ObjectProperty(obo:BFO_0000050)) Declaration(ObjectProperty(:317343)) Declaration(AnnotationProperty(oio:hasDbXref)) Declaration(AnnotationProperty(efo:alternative_term)) Declaration(AnnotationProperty(efo:definition)) Declaration(AnnotationProperty(<http://www.orpha.net/ORDO/Orphanet_#symbol>))
AnnotationAssertion(rdfs:label :C001 "phenome") AnnotationAssertion(rdfs:label :C010 "genetic material")
AnnotationAssertion(rdfs:label :100 "group of disorders") SubClassOf(:100 :C001)
AnnotationAssertion(rdfs:label :200 "Alexander disease") SubClassOf(:200 :100) SubClassOf(:200 ObjectSomeValuesFrom(obo:BFO_0000050 :300))
AnnotationAssertion(efo:alternative_term :200 "AxD") AnnotationAssertion(efo:definition :200 "A rare neurodegenerative disorder.")
AnnotationAssertion(oio:hasDbXref :200 "MeSH:D038261") AnnotationAssertion(oio:hasDbXref :200 "ICD-10:E75.2") AnnotationAssertion(oio:hasDbXref :200 "UMLS:C0270726")
AnnotationAssertion(rdfs:label :300 "leukodystrophy") SubClassOf(:300 :100)
AnnotationAssertion(rdfs:label :400 "glial fibrillary acidic protein") AnnotationAssertion(<http://www.orpha.net/ORDO/Orphanet_#symbol> :400 "GFAP") AnnotationAssertion(oio:hasDbXref :400 "HGNC:4235") SubClassOf(:400 :C010) SubClassOf(:400 ObjectSomeValuesFrom(:317343 :200))
AnnotationAssertion(rdfs:label :900 "withdrawn") SubClassOf(:900 :100)
)
X
cat > tmp/unmerge.owl <<'X'
Prefix(:=<http://www.orpha.net/ORDO/Orphanet_>)
Prefix(rdfs:=<http://www.w3.org/2000/01/rdf-schema#>)
Ontology(<http://example.org/unmerge>
AnnotationAssertion(rdfs:label :900 "withdrawn") SubClassOf(:900 :100)
)
X
cat > sources/omim/omim-src.ttl <<'X'
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix oio: <http://www.geneontology.org/formats/oboInOwl#> .
@prefix bl: <https://w3id.org/biolink/vocab/> .
@prefix e: <https://omim.org/entry/> .
@prefix ps: <https://www.omim.org/phenotypicSeries/> .
<https://example.org/omim.ttl> a owl:Ontology .
bl:category a owl:AnnotationProperty . oio:hasExactSynonym a owl:AnnotationProperty . oio:hasDbXref a owl:AnnotationProperty .
e:203450 a owl:Class ; rdfs:label "ALEXANDER DISEASE" ; oio:hasExactSynonym "ALXDRD" , "DEMYELINOGENIC LEUKODYSTROPHY, FORMERLY" ; oio:hasDbXref "UMLS:C0270726" ; bl:category bl:Disease ; rdfs:subClassOf ps:PS100 .
e:137780 a owl:Class ; rdfs:label "GLIAL FIBRILLARY ACIDIC PROTEIN; GFAP" ; bl:category bl:Gene .
ps:PS100 a owl:Class ; rdfs:label "Leukodystrophy" ; bl:category bl:Disease .
X
