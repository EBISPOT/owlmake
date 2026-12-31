# The release whose ROBOT wrote `expect`, which names `a#Aa` in OBO by its last part.
ODK_VERSION_MAKEFILE = v1.6.1

# The target is the file the last line of its recipe leaves, whatever that line did to it.
comment.ofn: a.ofn
	robot convert -i a.ofn -o $@
	echo '# a comment' >> $@

on-one-line.ofn: a.ofn
	robot merge -i a.ofn -o $@ && echo '# a comment' >> $@

xml.owl: a.ofn
	robot merge -i a.ofn -i b.ofn -o $@
	echo '<!-- a comment -->' >> $@

declarations.ofn: a.ofn
	robot filter -i a.ofn --term http://example.org/a#Aa -o $@
	sed -i '/^Declaration/d' $@

script.ofn: a.ofn
	robot merge -i a.ofn -i b.ofn -o $@
	./edit.sh $@

no-prerequisite.ofn:
	robot merge -i a.ofn -i b.ofn -o $@
	./edit.sh $@

in-a-loop.ofn: a.ofn
	robot merge -i a.ofn -o $@
	for w in one two; do echo "# $$w" >> $@; done

in-an-if.ofn: a.ofn
	robot convert -i a.ofn -o $@
	if [ -f b.ofn ]; then echo '# a comment' >> $@; fi

tolerated.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./edit.sh $@ || true

answered.ofn: a.ofn
	robot merge -i a.ofn -o $@
	test -f nosuch || ./edit.sh $@

staged.ofn: a.ofn
	robot merge -i a.ofn -i b.ofn -o $@.tmp.ofn && mv $@.tmp.ofn $@
	./edit.sh $@

# The other format is what the command after it reads and edits.
obo.ofn: a.ofn
	robot convert -i a.ofn -f obo -o $@
	echo '! a comment' >> $@

# The date of the target is the one its recipe gave it, for what is made from it.
dated.ofn: a.ofn
	robot convert -i a.ofn -o $@
	touch -d '2020-01-01 12:00' $@
dated.txt: dated.ofn
	date -r dated.ofn +%Y-%m-%d > $@

# An ontology command after the edit goes on from the edited file.
edited-twice.ofn: a.ofn
	robot merge -i a.ofn -i b.ofn -o $@
	sed -i 's/#Bb/#Cc/' $@
	robot annotate -i $@ --ontology-iri http://example.org/c.owl -o $@
	./edit.sh $@

# A later line works on an ontology, and makes nothing of the target.
beside.ofn: a.ofn
	robot convert -i a.ofn -o $@
	robot merge -i a.ofn -i b.ofn -o beside.side.ofn
edited-beside.ofn: a.ofn
	robot merge -i a.ofn -o $@
	robot merge -i a.ofn -i b.ofn -o edited-beside.side.ofn
	./edit.sh $@
queried.ofn: a.ofn
	robot merge -i a.ofn -o $@
	./edit.sh $@
	robot query -i $@ --query classes.rq queried.csv
generated.ofn: a.ofn
	./gen.sh $@
	robot merge -i a.ofn -i b.ofn -o generated.side.ofn
generated-and-merged.ofn: a.ofn
	./gen.sh $@
	robot merge -i $@ -i b.ofn -o $@
beside-tolerated.ofn: a.ofn
	robot merge -i a.ofn -o $@ || true
	robot merge -i a.ofn -i b.ofn -o beside-tolerated.side.ofn

# A line that reads the target reads what the line before it wrote.
counted.ofn: a.ofn
	robot merge -i a.ofn -o $@
	robot merge -i a.ofn -i b.ofn -o counted.side.ofn
	grep -c Class $@ > counted.txt
	robot merge -i b.ofn -o $@
tested.ofn: a.ofn
	robot merge -i a.ofn -o $@
	test -s $@
