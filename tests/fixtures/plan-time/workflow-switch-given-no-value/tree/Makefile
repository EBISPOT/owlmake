ifeq ($(IMP),true)
imp.txt:
	echo "modules cut" > $@
else
imp.txt:
	echo "modules kept" > $@
endif
ifeq ($(PAT),true)
pat.txt:
	echo "patterns" > $@
else
pat.txt:
	echo "no patterns" > $@
endif
ifdef MIR
MIRRORS = fetched
else
MIRRORS = kept
endif
out.txt: imp.txt pat.txt
	cat $^ > $@
	echo "mirrors $(MIRRORS)" >> $@
