MIR = true
ifeq ($(MIR),true)
MERGE = true
ifeq ($(MERGE),true)
merged.txt: a.txt b.txt
	cat $^ > $@
endif
endif
ifeq ($(strip $(MERGE)),true)
SOURCE = merged.txt
else
SOURCE = a.txt
endif
out.txt: $(SOURCE)
	cat $^ > $@
ifeq ($(LOUD),yes)
loud.txt: a.txt
	cat $^ > $@
endif
