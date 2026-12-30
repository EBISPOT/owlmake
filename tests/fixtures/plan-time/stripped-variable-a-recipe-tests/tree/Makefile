# A recipe tests a variable without the blanks its value is given with.
IMP=true # a comment, and the blank before it
IMP_LARGE = true
X = a  # with blanks
Y ?= p  q 
define mirror-ontology
	@if [ "$(strip $(IMP_LARGE))" = "true" ]; then \
		echo "mirroring $(1)"; \
		cp $(1).src tmp/$(1).owl; \
		if [ "$(strip $(3))" = "force" ] || ! cmp -s tmp/$(1).owl mirror/$(1).owl ; then \
			echo "UPDATING" && cp tmp/$(1).owl mirror/$(1).owl; \
		else \
			echo "IGNORING"; \
		fi; \
	fi
endef
.PHONY: mirror-a
mirror-a:
	$(call mirror-ontology,a,,force)
mirror/%.owl:
	$(call mirror-ontology,$*,,)
out.txt: mirror-a mirror/b.owl
	echo "[$(strip $(X))] [$(strip $(Y))] $(strip $(Y)) [$(X)] [$(Y)]" > $@
	if [ "$(strip $(X))" = "a" ]; then echo is >> $@; else echo not >> $@; fi
	if [ "$(strip $(Y))" = "p q" ]; then cp in.txt $(strip $(X)).txt; fi
	if [ "$(strip $(IMP))" = "true" ]; then echo imports >> $@; fi
	ls mirror >> $@
