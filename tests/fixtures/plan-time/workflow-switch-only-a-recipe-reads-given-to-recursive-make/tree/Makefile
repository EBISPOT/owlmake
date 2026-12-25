PAT = true
IMP = false
out.txt:
	$(MAKE) inner.txt PAT=false
	$(MAKE) other.txt
	cat inner.txt other.txt > $@
inner.txt other.txt:
	echo "pat=$(PAT) imp=$(IMP) env=$$PAT" > $@
	if [ $(PAT) = true ] && [ $(IMP) = true ]; then echo "both" >> $@; else echo "not both" >> $@; fi
