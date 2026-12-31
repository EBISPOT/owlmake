# In `LIST || command`, the command runs where the list fails, and what stands
# before the list is no part of it.
later-line.txt:
	echo first > $@
	test -f nosuch || echo caught >> $@

whole-list.txt:
	test -f a.ofn && test -f nosuch || echo caught > $@

twice.txt:
	false || false || echo third > $@

goes-on.txt:
	test -f nosuch || echo one > $@ && echo two >> $@ || echo three >> $@

# `flag` appears after the plan is written.
flagged.txt:
	grep -q on flag && cp flag $@ || echo absent > $@

# The shell goes on past a command that fails before a `;`.
after-a-semicolon.txt:
	false; test -f a.ofn || echo caught > $@; echo end >> $@

in-an-if.txt:
	if [ -f a.ofn ]; then false; test -f nosuch || echo caught > $@; fi

# An ontology command that fails for want of its input, and one that does not.
replaced.ofn: a.ofn
	robot convert -i nosuch.ofn -o $@ || cp a.ofn $@

kept.ofn: a.ofn
	robot convert -i a.ofn -o $@ || echo failed > $@

beside.ofn: a.ofn
	robot convert -i a.ofn -o $@
	robot convert -i nosuch.ofn -o beside-side.ofn || echo failed > beside.txt

staged.ofn: a.ofn b.ofn
	robot merge -i a.ofn -i b.ofn -o staged.tmp.ofn && robot convert -i nosuch.ofn -o $@ || cp staged.tmp.ofn $@

edited.ofn: a.ofn
	robot merge -i a.ofn -o $@
	grep -q nosuch $@ || sed -i s/example.org/example.com/g $@

merged.ofn: a.ofn b.ofn
	robot merge -i a.ofn -o $@ || touch merged.txt
	robot merge -i $@ -i b.ofn -o $@

reported.txt: a.ofn
	robot validate-profile --profile DL -i a.ofn -o $@ || { cat $@ && exit 1; }

# The target is what the answering command puts there, and what the line before
# it wrote where nothing is put there.
copied.ofn: a.ofn b.ofn
	robot merge -i a.ofn -o $@
	test -f nosuch || cp b.ofn $@

copied-and-annotated.ofn: a.ofn b.ofn
	robot merge -i a.ofn -o $@
	test -f nosuch || cp b.ofn $@
	robot annotate -i $@ --ontology-iri http://example.org/annotated.owl -o $@

not-copied.ofn: a.ofn
	robot merge -i a.ofn -o $@
	cp nosuch.ofn $@ || echo no > not-copied.txt
