## Customize Makefile settings for optd

# Options of the repository's own, handed to owltools by the rules below, as
# UBERON hands `$(QELK)` and `$(RPT_STAGE_RELS)` to its reports.
QELK = --silence-elk
STAGE_RELS = RO:0002496 RO:0002497

$(REPORTDIR)/optd-dv.txt: $(ONT).owl | $(REPORTDIR)
	$(OWLTOOLS) --no-debug $<  $(QELK) --run-reasoner -r elk -u > $@.tmp && grep UNSAT $@.tmp > $@

$(REPORTDIR)/optd-stages.tsv: $(ONT).owl | $(REPORTDIR)
	$(OWLTOOLS) $< --reasoner mexr --export-parents -p $(STAGE_RELS) -o $@.tmp && mv $@.tmp $@
