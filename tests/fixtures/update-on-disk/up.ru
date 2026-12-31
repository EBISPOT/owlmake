PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
DELETE { ?s rdfs:label ?l } INSERT { ?s rdfs:label ?u } WHERE { ?s rdfs:label ?l BIND(UCASE(?l) AS ?u) }
