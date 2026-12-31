IMP ?= true
out.txt:
	echo "imports $(IMP) patterns $(PAT)" > $@
	if [ "$(PAT)" = true ]; then echo "patterns" >> $@; fi
	if [ $(IMP) = true ]; then echo "imports" >> $@; fi
