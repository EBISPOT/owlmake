#!/bin/bash
# hpo-import-terms.sh TREE
cd "$1/src/ontology/imports" || exit 1
printf 'http://purl.obolibrary.org/obo/PATO_0001894\n' >> pato_terms.txt; printf 'NBO:0000313\n' >> nbo_terms.txt; printf '\nhttp://purl.obolibrary.org/obo/UBERON_0002107\n' >> uberon_terms.txt
