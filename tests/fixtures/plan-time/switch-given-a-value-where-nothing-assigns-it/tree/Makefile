MIR = true
ifeq ($(MIR),true)
MERGE = true
ifeq ($(MERGE),true)
merged.txt: a.txt b.txt
	cat $^ > $@
endif
endif
ifeq ($(MERGE),true)
SOURCE = merged.txt
else
SOURCE = a.txt
endif
out.txt: $(SOURCE)
	cat $^ > $@
