SPARQLDIR = ../sparql
ROBOT = robot
SRC = edit.owl
SPARQL_TAGS = $(patsubst %.sparql, %, $(notdir $(wildcard $(SPARQLDIR)/tags/*-tags.sparql)))
SPARQL_QC = $(patsubst %.sparql, %, $(notdir $(wildcard $(SPARQLDIR)/qc/qc-*.sparql)))
SPARQL_QC_KEPT = $(filter-out qc-skip, $(SPARQL_QC))

tmp/tags.ttl: $(SRC)
	$(ROBOT) reason -i $< query -f ttl --queries $(foreach V,$(SPARQL_TAGS),$(SPARQLDIR)/tags/$V.sparql) --output-dir tmp/
	$(ROBOT) merge $(addprefix -i , $(foreach V,$(SPARQL_TAGS),tmp/$V.ttl)) -o $@

qc.txt: $(SRC)
	$(ROBOT) verify -i $< --queries $(foreach V,$(SPARQL_QC_KEPT),$(SPARQLDIR)/qc/$V.sparql) -O reports/ && touch $@

PARTS = $(patsubst %.sparql,parts/%.owl,$(notdir $(wildcard $(SPARQLDIR)/tags/*-tags.sparql)))

parts/%.owl: $(SPARQLDIR)/tags/%.sparql $(SRC)
	$(ROBOT) query -i $(SRC) --query $< tmp/$*.part.ttl
	$(ROBOT) merge -i tmp/$*.part.ttl annotate --ontology-iri http://example.org/$*.owl -o $@

all_parts: $(PARTS)
