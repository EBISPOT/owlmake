# What a build makes with `babelon convert`: tests/babelon.rs builds it.
all: line.owl line.json loop.owl merged.ofn merged.owl read.ofn

line.owl: build.babelon.tsv
	babelon -q convert $< --output-format owl -o $@

line.json: build.babelon.tsv
	babelon -q convert $< -t json -o $@

loop.owl: build.babelon.tsv
	for f in $<; do babelon -q convert $$f --output-format owl -o $@; done

merged.ofn merged.owl: build.babelon.tsv
	babelon -q convert $< --output-format owl -o $@.tmp
	robot merge -i $@.tmp annotate --ontology-iri http://example.org/$@ -o $@
	rm -f $@.tmp

read.ofn: line.owl
	robot convert -i $< -f ofn -o $@
