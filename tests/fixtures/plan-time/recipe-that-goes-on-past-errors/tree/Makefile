# `.IGNORE` names the targets whose recipes go on past a line that fails, as one that marks each with a `-` does.
LISTED = list.txt last.txt
FAST = true

goal: plain.txt

.IGNORE: plain.txt $(LISTED)
.IGNORE: loop.txt copied.txt marked.txt made.ofn assigned.txt a.made g1.txt g2.txt
ifeq ($(FAST),true)
.IGNORE: switched.txt
endif

plain.txt:
	false
	echo made > $@

list.txt:
	false; echo a > list.after.txt
	false && echo b > list.never.txt
	echo made > $@

last.txt:
	echo made > $@
	false

loop.txt:
	for f in a b; do echo $$f >> loop.log; false; done
	echo made > $@

copied.txt:
	cp nosuch.txt copied.never.txt
	-false
	echo made > $@

marked.txt:
	@false
	@-false
	echo made > $@

made.ofn: a.ofn
	robot annotate -i nosuch.ofn --ontology-iri http://example.org/never.ofn -o never.ofn
	robot annotate -i $< --ontology-iri http://example.org/made.ofn -o made.part.ofn
	cp made.part.ofn $@

assigned.txt:
	@$(eval X := 1)
	false
	echo $(X) > $@

# One name of those a pattern rule makes.
%.made:
	false || echo $* > $@
	test $* = b

g1.txt g2.txt &:
	false
	echo 1 > g1.txt
	echo 2 > g2.txt

switched.txt:
	false
	echo made > $@

needs.txt: plain.txt last.txt
	cat $^ > $@
