a.txt: v.txt
	cp v.txt side.txt && touch $@

out.txt: a.txt
	echo $(shell head -1 side.txt) > $@
