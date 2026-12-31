# The pattern for any mirror needs `mirror-a` by its whole name, and that has its rule with
# `IMP=true` alone. With the switch off a mirror that is there stands, and one that is not cannot
# be made.
IMP = true
IMPORTS = a

out.txt:
	$(MAKE) IMP=false mirror/a.owl || echo no mirror >> runs.txt
	echo old > mirror/a.owl
	touch -d '1 hour ago' mirror/a.owl
	$(MAKE) IMP=false mirror/a.owl
	cp mirror/a.owl kept.txt
	$(MAKE) mirror/a.owl
	cat runs.txt kept.txt mirror/a.owl > $@

ifeq ($(IMP),true)
mirror-a:
	echo asked for the mirror >> runs.txt
.PHONY: mirror-a
endif

mirror/%.owl: mirror-a
	cp up/a.ofn $@
