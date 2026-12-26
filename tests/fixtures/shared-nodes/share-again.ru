PREFIX : <http://example.org/shared#>
PREFIX s: <http://e.org/s#>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX owl: <http://www.w3.org/2002/07/owl#>
INSERT { ?d rdfs:subClassOf ?n . ?d a owl:Class . [] a owl:Axiom ; owl:annotatedSource ?d ; owl:annotatedProperty rdfs:subClassOf ; owl:annotatedTarget ?n ; s:src "new" ; :src "new" }
WHERE { ?c rdfs:subClassOf ?n . FILTER(isBlank(?n)) BIND(IRI(CONCAT(STR(?c),"-too")) AS ?d) }
