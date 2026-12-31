# `mirror/%.owl: mirror-%` has no recipe, so it makes a mirror of nothing: what makes one is
# `mirror-a`, and that is there with `IMP=true` alone. A mirror that is there stands in every run,
# and one that is not cannot be made.
IMP = false
IMPORTS = a

out.txt:
	$(MAKE) IMP=true mirror/a.owl || echo no mirror >> runs.txt
	echo old > mirror/a.owl
	touch -d '1 hour ago' mirror/a.owl
	$(MAKE) IMP=true imports/a_import.owl
	$(MAKE) imports/a_import.owl
	$(MAKE) mirror/a.owl
	cat runs.txt imports/a_import.owl > $@

imports/%_import.owl: mirror/%.owl
	cp $< $@
	echo cut >> runs.txt

ifeq ($(IMP),true)
mirror-a:
	echo asked for the mirror >> runs.txt
.PHONY: mirror-a
endif

mirror/%.owl: mirror-%
