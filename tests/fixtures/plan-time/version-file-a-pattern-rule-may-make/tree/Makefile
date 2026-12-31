# The release version is what a file holds, which a pattern rule makes where there is
# something to make it from. A build that does not ask for that file reads it as it is.
VERSION = $(shell cat n.txt)

all: out.txt

out.txt: src/one.txt
	echo "$(VERSION)" > $@

%.txt: %.src
	cp $< $@
