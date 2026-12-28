# A recipe reads a file that a pattern rule makes where there is something to make it from.
# Whether there is differs from tree to tree, and what the plan says does not.
all: out.owl

out.owl: in.ofn
	robot annotate --input $< --version-iri http://x.org/$(shell cat n.txt)/out.owl --output $@

told.txt: in.ofn
	echo "n is $(shell cat n.txt)" > $@

%.txt: %.src
	cp $< $@
