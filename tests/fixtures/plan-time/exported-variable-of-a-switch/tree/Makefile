PAT = true
ifeq ($(PAT),true)
export MODE = patterns
export ONLY = on
x.txt:
	echo "x $$MODE" > $@
else
export MODE = none
x.txt:
	echo "kept $$MODE" > $@
endif
export SAME = same
out.txt: x.txt
	echo "$$MODE/$$ONLY/$$SAME" > $@
	cat x.txt >> $@
