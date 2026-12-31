# What a file holds is read into a line as its shell reads what `cat` prints there: as
# words of their own outside quotes, and as nothing but text.
NOW := $(shell cat now.txt)
WHEN = $(shell cat when.txt)

backticks.txt:
	echo `cat name.txt` > $@
	echo "`cat name.txt`" >> $@

shell.txt:
	echo $(shell cat name.txt) $(NOW) $(WHEN) > $@
	echo "$(shell cat plain.txt)" >> $@

by-function.txt:
	echo $(firstword $(shell cat plain.txt)) $(addprefix v,$(shell cat word.txt)) > $@

piped.txt:
	echo `cat name.txt` | tr a c > $@
	echo `cat semicolon.in.txt` | cat >> $@

spaced.txt:
	echo "`cat spaced.in.txt`" > $@
	echo `cat spaced.in.txt` >> $@

semicolon.txt:
	echo `cat semicolon.in.txt` > $@

pattern.txt:
	echo `cat pattern.in.txt` > $@

looped.txt:
	for w in `cat words.in.txt`; do echo $$w >> $@; done

copied.txt:
	cp `cat path.in.txt` $@

several.txt:
	cat `cat paths.in.txt` > $@

moved.txt:
	touch x.tmp y.tmp
	mkdir -p gone
	mv `cat gone.in.txt` gone/
	echo done > $@

needs.txt: $(shell cat need.in.txt)
	cat $^ > $@

args.ofn: a.ofn
	robot annotate -i $< --annotation rdfs:comment "`cat spaced.in.txt`" -o $@

option.ofn: a.ofn
	robot annotate -i $< `cat options.in.txt` -o $@

iri.ofn: a.ofn
	robot annotate -i $< --ontology-iri http://example.org/`cat plain.txt` -o $@

iri-by-make.ofn: a.ofn
	robot annotate -i $< --ontology-iri http://example.org/$(shell cat plain.txt)/x.owl -o $@

iri-quoted.ofn: a.ofn
	robot annotate -i $< --ontology-iri "http://example.org/`cat word.txt`/x.owl" -o $@

input.ofn: a.ofn
	robot convert -i `cat ont.txt` -o $@

input-by-make.ofn: a.ofn
	robot convert -i $(shell cat ont.txt) -o $@
