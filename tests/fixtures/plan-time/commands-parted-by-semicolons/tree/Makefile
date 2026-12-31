# The shell goes on past a command that fails to what follows the `;`, and the line's last
# command says whether the line failed.
one.txt:
	false ; echo one > $@

file-command.txt:
	cp nosuch.txt x.txt ; echo done > $@

folder.txt:
	mkdir folder ; mkdir folder ; echo done > $@

several.txt:
	echo first > $@ ; false ; ls nosuch ; echo last >> $@

next-line.txt:
	false ; true
	echo next > $@

ended.txt:
	echo ended > $@ ;

list.txt:
	echo first > $@ && false && echo no >> $@ ; echo last >> $@

tolerated.txt:
	false ; false || true ; echo last > $@

answered.txt:
	false || { echo answered > $@; false; } ; echo last >> $@

in-an-if.txt:
	if [ -f a.ofn ]; then false ; echo inside > $@ ; fi

after-an-if.txt:
	if [ -f a.ofn ]; then false ; fi ; echo after > $@

nothing-left.txt:
	if [ -s empty.txt ]; then grep x empty.txt > left.txt ; if [ -s left.txt ]; then echo some > $@ ; else echo none > $@ ; fi ; fi

make.txt:
	$(MAKE) -s nosuch ; echo made > $@

# Ontology commands: each opens its own file and writes its own.
missing-input.ofn: a.ofn
	robot convert -i nosuch.ofn -o missing-input.side.ofn ; robot convert -i a.ofn -o $@

failing-check.ofn: a.ofn
	robot verify -i a.ofn --queries classes.rq -O . ; robot merge -i a.ofn -i b.ofn -o $@

target-first.ofn: a.ofn
	robot merge -i a.ofn -o $@ ; robot merge -i a.ofn -i b.ofn -o target-first.side.ofn

target-twice.ofn: a.ofn
	robot merge -i a.ofn -o $@ ; robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@

not-written.ofn: a.ofn
	robot merge -i a.ofn -o $@
	robot merge -i nosuch.ofn -o $@ ; echo tried > not-written.txt

ontology-in-an-if.ofn: a.ofn
	if [ -f a.ofn ]; then robot convert -i nosuch.ofn -o $@ ; robot convert -i b.ofn -o $@ ; fi

command-between.ofn: a.ofn
	robot merge -i a.ofn -o $@ ; false ; echo '# a comment' >> $@
