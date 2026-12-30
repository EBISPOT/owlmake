# The rule of a file stands under a switch, and another variable has it made in every run. A
# recipe gives a make both, and a run may give either.
MIR = true

out.txt:
	$(MAKE) maps/a.tsv
	cp maps/a.tsv kept.txt
	$(MAKE) MIR=false REFRESH=true maps/a.tsv
	cat maps/a.tsv >> kept.txt
	$(MAKE) MIR=true REFRESH=true maps/a.tsv
	cat kept.txt maps/a.tsv > $@

.PHONY: .FORCE
ifeq ($(REFRESH),true)
maps/a.tsv: .FORCE
endif
ifeq ($(MIR),true)
maps/a.tsv:
	cp $(MAP) $@
endif
MAP = src/a.tsv
