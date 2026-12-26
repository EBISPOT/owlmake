# The value of each of the last two switches is made of the first, or given under it.
IMP = true
PAT = $(IMP)
ifeq ($(IMP),true)
KEEP = true
imp.txt:
	echo "imports" > $@
else
KEEP = false
imp.txt:
	echo "no imports" > $@
endif
ifeq ($(PAT),true)
pat.txt:
	echo "patterns" > $@
else
pat.txt:
	echo "no patterns" > $@
endif
ifeq ($(KEEP),true)
kept.txt:
	echo "made" > $@
only.txt:
	echo "made while kept" > $@
endif
out.txt: imp.txt pat.txt
	cat $^ > $@
	if [ -f kept.txt ]; then cat kept.txt >> $@; fi
