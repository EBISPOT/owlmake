EXTRA =
out.txt: base.txt $(EXTRA)
	cat $^ > $@
LATER =
second.txt: $(LATER)
	echo "second=$^" > $@
LATER = base.txt
