# The recipe of the mirror reads an ontology by its IRI, with the catalog of the build, which says
# that the IRI is the module cut from that mirror. So the mirror is made of the module there is, and
# nothing is asked of the web.
ROBOT = robot --catalog catalog-v001.xml
IMPORTS = v
TMPDIR = tmp
MIRRORDIR = mirror
IMP = true
MIR = true

out.txt: mirror/v.owl
	cp $< $@

ifeq ($(MIR),true)
.PHONY: mirror-v
mirror-v:
	$(ROBOT) convert -I http://example.org/v -o $(TMPDIR)/$@.owl
$(MIRRORDIR)/%.owl: mirror-%
	if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi
endif

ifeq ($(IMP),true)
imports/v_import.owl: mirror/v.owl
	if [ $(IMP) = true ]; then cp $< $@; fi
endif
