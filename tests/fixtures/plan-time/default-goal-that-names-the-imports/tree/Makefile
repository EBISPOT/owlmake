# The default goal names the imports, of which the release file needs none: a build given
# no goal makes them first, and one after a mirror is newer makes that module again.
ONT = x
SRC = x-edit.ofn
IMPORTS = a b
ASSETS = x.owl
RELEASE_ASSETS = $(ASSETS)

all: all_imports x.owl

out.txt:
	$(MAKE)
	echo "# up to date" >> runs.txt
	$(MAKE)
	echo "# the mirror of a is newer" >> runs.txt
	touch -d '1 minute ago' imports/a_import.owl
	$(MAKE)
	ls imports > $@
	cat runs.txt >> $@

.PHONY: all all_imports
all_imports: imports/a_import.owl imports/b_import.owl

x.owl: $(SRC)
	cat $< > $@
	echo made $@ >> runs.txt

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl
