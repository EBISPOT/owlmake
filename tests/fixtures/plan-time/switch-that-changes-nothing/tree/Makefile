IMP = true
MIR = true

out.txt: in.txt
	cp $< $@

ifeq ($(IMP),true)
.PRECIOUS: imports/%_import.txt
endif

ifeq ($(MIR),true)
mirror/%.txt: in.txt
	cp $< $@
endif
