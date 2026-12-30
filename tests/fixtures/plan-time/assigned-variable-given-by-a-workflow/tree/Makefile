PARTS = a.txt b.txt
KIND = short

out.txt: $(PARTS)
	cat $^ > $@
	echo "$(KIND)" >> $@

%.txt: %.in
	cp $< $@
