X = false
TSV =
COUNTED =
ifeq ($(X),true)
out.txt: $(TSV)
	echo "on $^" > $@
counted.txt: $(COUNTED)
	echo "there are $(words $^)" > $@
else
out.txt: $(TSV)
	echo "off $^" > $@
counted.txt: $(COUNTED)
	echo "these $^" > $@
endif
