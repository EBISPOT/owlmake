all: base.txt

base.txt:
	echo base > $@

# A pattern rule nothing else names, asked for by name.
diffr-%:
	printf 'left %s\n' $* | tee diff_$(shell echo $* | tr -cd '[:alnum:]._-').txt > /dev/null

# One whose prerequisite is a target of the build.
note-%.txt: base.txt
	echo "note $*" > $@

# A chain: the intermediates are made on the way, and removed once the goal
# is built.
update-%-mappings: tmp/new-%.owl
	cat $< > mappings-$*.txt

tmp/new-%.owl: tmp/new-%.tsv
	cp $< $@

tmp/new-%.tsv:
	mkdir -p tmp
	echo "matches $*" > $@
