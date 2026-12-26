# One rule for a release file and a second file, whose recipe writes both: it runs once,
# for the target that is asked for first, and the other is up to date then.
ONT = x
SRC = x-edit.ofn
ROBOT = robot
RELEASE_ASSETS = $(ONT).owl

out.txt:
	$(MAKE) $(ONT).owl
	ls tmp > $@
	echo "# the second file, and what is made of it" >> runs.txt
	$(MAKE) tmp/$(ONT).ofn copy.txt
	echo "# the source is newer" >> runs.txt
	touch -d '1 minute ago' $(ONT).owl tmp/$(ONT).ofn copy.txt
	$(MAKE) $(ONT).owl copy.txt
	cat runs.txt copy.txt >> $@

$(ONT).owl tmp/$(ONT).ofn: $(SRC)
	mkdir -p tmp
	echo run for $@ >> runs.txt
	$(ROBOT) merge -i $< \
		annotate --ontology-iri http://e.org/x.owl -o $(ONT).owl \
		convert -f ofn -o tmp/$(ONT).ofn

copy.txt: tmp/$(ONT).ofn
	cat $< > $@
	echo made $@ >> runs.txt
