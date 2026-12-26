# With -k the imports that come after one that fails are made all the same, and without
# it they are not.
ONT = x
IMPORTS = a b c
IMPORT_FILES = $(patsubst %, imports/%_import.owl, $(IMPORTS))

out.txt: a.ofn
	-$(MAKE) -k all_imports
	mv imports kept
	-$(MAKE) all_imports
	echo made > $@

.PHONY: all_imports
all_imports: $(IMPORT_FILES)

imports/%_import.owl: mirror/%.owl
	mkdir -p imports && sed s/one/module/ $< > $@

mirror/a.owl mirror/c.owl: a.ofn
	mkdir -p mirror && cp $< $@

mirror/b.owl: a.ofn
	mkdir -p mirror && cp nowhere $@
