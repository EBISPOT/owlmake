# The default goal names the modules ahead of a release file that needs them. They are made
# first, in the order they are named, and one that cannot be made ends the build there.
# Under `-k` the release is come to all the same, and does not try that module again.
ONT = x
SRC = x-edit.ofn
IMPORTS = a b
RELEASE_ASSETS = $(ONT).owl

all: all_imports $(ONT).owl

out.txt:
	-$(MAKE)
	echo "# the mirror of a is there" >> runs.txt
	cp upstream/a.ofn mirror/a.owl
	touch broken
	-$(MAKE) -k
	echo "# it can be cut" >> runs.txt
	rm broken
	$(MAKE)
	cp runs.txt $@

.PHONY: all all_imports
all_imports: imports/b_import.owl imports/a_import.owl

$(ONT).owl: $(SRC) imports/a_import.owl imports/b_import.owl
	cat $^ > $@
	echo made $@ >> runs.txt

imports/a_import.owl: mirror/a.owl
	echo cutting $@ >> runs.txt
	test ! -e broken
	cat $< > $@
	echo made $@ >> runs.txt
imports/b_import.owl: mirror/b.owl
	cat $< > $@
	echo made $@ >> runs.txt
