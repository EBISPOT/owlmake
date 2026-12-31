# A target is made from a file no rule makes: the recipe of a target made before it writes
# the file on the way to its own.
script.txt:
	./write.sh script.side.txt
	echo made > $@
from-script.txt: script.side.txt
	cp $< $@

redirect.txt:
	echo made > $@
	echo beside > redirect.side.txt
from-redirect.txt: redirect.side.txt
	cp $< $@

concatenated.txt: words.txt
	cat words.txt words.txt > concatenated.side.txt
	sort -u words.txt -o $@
from-concatenated.txt: concatenated.side.txt
	cp $< $@

ontology.ofn: a.ofn
	robot convert -i a.ofn -o ontology.side.ofn annotate --ontology-iri http://example.org/x.owl -o $@
from-ontology.ofn: ontology.side.ofn b.ofn
	robot merge -i $< -i b.ofn -o $@

copied.txt: words.txt
	mkdir -p folder
	cp words.txt folder/
	echo made > $@
from-copied.txt: folder/words.txt
	sort $< > $@

# The terms a step removes are such a file too, which its rule does not name.
terms.txt:
	./write.sh terms.list.txt http://example.org/a#Aa
	echo made > $@
from-terms.ofn: a.ofn
	robot remove -i a.ofn --term-file terms.list.txt -o $@

# Needed through another target.
chain.txt:
	./write.sh chain.side.txt
	echo made > $@
chain.middle.txt: chain.side.txt
	cp $< $@
from-chain.txt: chain.middle.txt
	cp $< $@

# One target needs the other, and lists it first.
both.txt: maker.txt maker.side.txt
	cat $^ > $@
maker.txt:
	./write.sh maker.side.txt
	echo made > $@
