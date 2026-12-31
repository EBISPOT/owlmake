# Recipes that run no ontology command. A first prerequisite whose name ends
# like an ontology's is data to them: any JSON at all, an OBO file edited as
# text.

redirected.json: in.json
	jq . < $< > $@

moved.json: in.json
	jq .a $< > $@.tmp && mv $@.tmp $@

piped.json: in.json
	cat $< | jq '.b = 2' > $@

scripted.json: in.json
	sh copy.sh $< $@.tmp
	mv $@.tmp $@

after-make.json: in.json
	$(MAKE) side.txt
	jq '.c = 3' $< > $@

before-make.json: in.json
	jq '.d = 4' $< > $@.tmp
	mv $@.tmp $@
	$(MAKE) side.txt

side.txt: note.txt
	cp $< $@

branched.json: in.json
	if [ -f note.txt ]; then jq -c . $< > $@; else echo no > $@; fi

tolerated.json: in.json
	jq . $< > $@
	jq .a.b.c $< 2> /dev/null || true

text.txt: in.json
	jq -r .a $< > $@

edited.obo: in.obo
	cp $< $@
	sed -i 's/one/two/' $@
	sed -i 's/two/three/' $@
