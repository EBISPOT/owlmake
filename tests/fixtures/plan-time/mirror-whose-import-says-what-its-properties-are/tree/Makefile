# The mirror is made of a vocabulary that says that one of its properties is under `q`, and an
# ontology it imports, found by the catalog of the build, says that `q` is an annotation property. So
# the property is one as well.
ROBOT = robot --catalog catalog-v001.xml
IMPORTS = v
TMPDIR = tmp
MIRRORDIR = mirror

out.txt: imports/v_import.owl
	cp $< $@

imports/v_import.owl: mirror/v.owl
	cp $< $@

.PHONY: mirror-v
mirror-v:
	$(ROBOT) convert -i up/v.ttl -o $(TMPDIR)/$@.owl
$(MIRRORDIR)/%.owl: mirror-%
	if [ -f $(TMPDIR)/mirror-$*.owl ]; then if cmp -s $(TMPDIR)/mirror-$*.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp $(TMPDIR)/mirror-$*.owl $@; fi; fi
