# make goes on with a recipe past a line it marks with a `-`, whatever the line comes to.
RUN = -robot
IGNORE = -

define both
-false
echo two > both.log
endef

semicolon.txt:
	-false ; false
	echo made > $@

list.txt:
	-false && touch list.never.txt
	-false || touch list.side.txt
	-touch list.first.txt && false && touch list.never.txt
	echo made > $@

branch.txt:
	-if [ -f a.ofn ]; then false ; fi
	-if [ -f nosuch.txt ]; then true ; else cp nosuch.txt branch.never.txt ; fi
	echo made > $@

loop.txt:
	-for f in a b; do echo $$f >> loop.log; false; done
	echo made > $@

leaves.txt:
	-echo a > leaves.side.txt ; exit 3
	-cd nosuch && touch leaves.never.txt
	echo made > $@

files.txt:
	-cp nosuch.txt files.never.txt
	-mkdir a.ofn
	-rm nosuch.txt
	-test -f nosuch.txt
	-echo a | grep b > files.side.txt
	echo made > $@

defined.txt:
	$(both)
	-$(MAKE) -s nosuch
	$(IGNORE)false
	-false && \
	  touch defined.never.txt
	-false # as it may
	echo made > $@
	-false

# Ontology commands: the line's first may open the recipe's own input, and each writes its own file.
line.ofn: a.ofn
	-robot convert -i nosuch.ofn -o line.never.ofn
	robot convert -i a.ofn -o $@

spelled.ofn: a.ofn
	@-robot convert -i nosuch.ofn -o spelled.never.ofn
	-@robot convert -i nosuch.ofn -o spelled.never.ofn
	- robot convert -i nosuch.ofn -o spelled.never.ofn
	$(RUN) convert -i nosuch.ofn -o spelled.never.ofn
	robot convert -i a.ofn -o $@

made.ofn: a.ofn
	-robot annotate -i $< --ontology-iri http://example.org/x.owl -o $@
	echo '# end' >> $@

not-made.ofn: a.ofn
	-robot convert -i nosuch.ofn -o $@
	echo done > not-made.txt

chain.ofn: a.ofn
	-robot convert -i a.ofn -o chain.side.ofn && robot convert -i nosuch.ofn -o chain.never.ofn && touch chain.never.txt
	robot convert -i chain.side.ofn -o $@

parts.ofn: a.ofn
	-robot convert -i nosuch.ofn -o parts.never.ofn ; robot convert -i a.ofn -o parts.side.ofn ; robot convert -i nosuch.ofn -o parts.never.ofn
	robot convert -i parts.side.ofn -o $@

kept.ofn: a.ofn
	robot convert -i a.ofn -o $@
	-robot annotate -i nosuch.ofn --ontology-iri http://example.org/x.owl -o $@

half.ofn: a.ofn
	-robot convert -i a.ofn -o $@ && false

edited.ofn: a.ofn
	robot convert -i a.ofn -o $@
	-sed -i 's/^)$$/) # edited/' $@ && false

checked.ofn: a.ofn
	robot convert -i a.ofn -o $@
	-robot verify -i $@ --queries classes.rq -O .

queried.csv: a.ofn
	-robot query -i a.ofn --query classes.rq $@
	-robot query -i a.ofn --query nosuch.rq queried.never.csv
