TSV =
all: $(filter-out b.txt %.bak,$(TSV))
	echo "needs $^ first $< of $(TSV)" > out
%.txt:
	echo $@ > $@
