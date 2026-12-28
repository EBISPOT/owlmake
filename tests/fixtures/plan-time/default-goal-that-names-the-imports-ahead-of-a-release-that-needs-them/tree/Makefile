# The default goal names the modules ahead of a release file that needs them. They are made
# first, in the order they are named, and one that cannot be made ends the build there.
ONT = x
SRC = x-edit.ofn
IMPORTS = a b
RELEASE_ASSETS = $(ONT).owl

all: all_imports $(ONT).owl

out.txt:
	-$(MAKE)
	echo "# the mirror of a is there" >> runs.txt
	cp upstream/a.ofn mirror/a.owl
	$(MAKE)
	cp runs.txt $@

.PHONY: all all_imports
all_imports: imports/b_import.owl imports/a_import.owl

$(ONT).owl: $(SRC) imports/a_import.owl imports/b_import.owl
	cat $^ > $@
	echo made $@ >> runs.txt

imports/a_import.owl: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt
imports/b_import.owl: mirror/b.owl
	cat $< > $@
	echo made $@ >> runs.txt
