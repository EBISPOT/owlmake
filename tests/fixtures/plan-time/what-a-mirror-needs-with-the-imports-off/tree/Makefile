# The rule of a mirror stands under either value of the switches, which its recipe tests
# (MONDO's `mirror-ncbigene`). With one of them off the recipe does nothing, and what the
# rule needs is made all the same: a query written from its template, by a rule that tests
# no switch, and two downloads, one of them beside the mirrors, by rules that do.
IMP=true
MIR=true
IMPORTS = a b

out.txt: edit.txt imports/merged_import.owl
	cat edit.txt > $@

imports/merged_import.owl: mirror/merged.owl
	if [ $(IMP) = true ]; then mkdir -p imports && cp $< $@; fi

imports/%_import.owl: mirror/merged.owl
	if [ $(IMP) = true ]; then mkdir -p imports && grep $* $< > $@; fi

.PHONY: mirror-a
mirror-a: mirror/a.nt a.rq got/b.nt | tmp
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cat mirror/a.nt a.rq got/b.nt > tmp/$@.owl; fi

.PHONY: mirror-b
mirror-b: | tmp
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp b.txt tmp/$@.owl; fi

mirror/%.owl: mirror-% | mirror
	if [ $(IMP) = true ] && [ $(MIR) = true ] && [ -f tmp/mirror-$*.owl ]; then cp tmp/mirror-$*.owl $@; fi

mirror/merged.owl: $(patsubst %, mirror/%.owl, $(IMPORTS))
	if [ $(IMP) = true ]; then cat $^ > $@; fi
.PRECIOUS: mirror/merged.owl mirror/a.owl mirror/b.owl

mirror/a.nt: | mirror
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp a.txt $@; fi
.PRECIOUS: mirror/a.nt

got/b.nt: | got
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp b.txt $@; fi
.PRECIOUS: got/b.nt

a.rq: a.rq.template
	sed s/TERMS/terms/ $< > $@

tmp mirror got:
	mkdir -p $@
