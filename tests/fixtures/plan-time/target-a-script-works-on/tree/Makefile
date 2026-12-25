# A line may work on the target and not say so: a script given part of its name, a
# pattern of file names, a name the shell makes. The target is there for it.
reads.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./count.sh reads

joined.t.ofn: a.ofn
	robot merge -i a.ofn -o $@ && ./count.sh joined

edits.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./edit.sh edits

edits-and-goes-on.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./edit.sh edits-and-goes-on
	robot annotate -i $@ --ontology-iri http://example.org/x.owl -o $@
	./count.sh edits-and-goes-on

moves.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./move.sh moves

interpreted.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	sh count.sh interpreted
	perl -ne 'BEGIN { @ARGV = ("inter" . "preted.t.ofn") } print if /Class/' > interpreted.classes.txt

pattern.t.ofn: a.ofn
	mkdir -p copies
	robot merge -i a.ofn -o $@
	cat patter?.t.ofn > pattern.all.txt
	cp patter*.ofn copies/

removed.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	rm remove?.t.ofn

looped.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	for f in loope*.ofn; do wc -l < $$f > looped.txt; done

variable.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	f=variable; wc -l < $$f.t.ofn > variable.txt

listed.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	ls | grep '^liste.*ofn' > listed.txt
	echo `ls liste*` > listed.too.txt

branch.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	if [ -f a.ofn ]; then ./count.sh branch; fi

tested.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	test -n "$$(ls teste*.ofn)" && echo there > tested.txt

tolerated.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./count.sh tolerated || true
	false || ./edit.sh tolerated

made.t.ofn: a.ofn
	robot merge -i a.ofn -o $@
	$(MAKE) made.lines.txt

made.lines.txt:
	./count.sh made
	mv made.count.txt $@

# What the lines before a script do with files they name is no concern of the target's.
later.t.ofn: a.ofn
	robot merge -i a.ofn -o later.side.ofn
	test ! -f later.t.ofn
	./count.sh later
	robot annotate -i later.side.ofn --ontology-iri http://example.org/later.owl -o $@
	sort a.ofn > later.sorted.txt
	./count.sh later
