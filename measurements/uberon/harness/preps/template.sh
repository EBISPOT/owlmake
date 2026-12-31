f=src/templates/hra-skeleton.template.tsv
sed -n 3p $f | sed 's/UBERON_1200005/UBERON_8999994/; s/acromial process of scapula/measured process/' >> $f
printf '#+ endpoint: nowhere\nPREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\nPREFIX obo: <http://purl.obolibrary.org/obo/>\nSELECT ?term ?label WHERE { ?term rdfs:subClassOf obo:UBERON_0002107 ; rdfs:label ?label } ORDER BY ?term\n' > src/sparql/measured.sparql
