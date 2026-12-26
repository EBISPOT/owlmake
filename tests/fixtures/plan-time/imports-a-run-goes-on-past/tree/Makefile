# With -i an import or a mirror that cannot be made is passed over, and what needs it is
# made all the same, as far as its own recipe can.
ONT = x
IMPORTS = a b c
IMPORT_FILES = $(patsubst %, imports/%_import.owl, $(IMPORTS))

out.txt: a.ofn
	$(MAKE) -i all_imports
	$(MAKE) -i needs-the-import.txt reads-the-import.txt mirror/b.owl
	echo made > $@

.PHONY: all_imports
all_imports: $(IMPORT_FILES)

imports/%_import.owl: mirror/%.owl
	mkdir -p imports && cp $< $@

mirror/a.owl mirror/c.owl: a.ofn
	mkdir -p mirror && cp $< $@

mirror/b.owl: a.ofn
	mkdir -p mirror && cp nowhere $@

needs-the-import.txt: imports/b_import.owl a.ofn
	echo made > $@

reads-the-import.txt: imports/b_import.owl
	cp $< $@
	cp a.ofn $@.after
