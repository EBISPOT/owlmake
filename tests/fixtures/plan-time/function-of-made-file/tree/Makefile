tmp/n.txt:
	mkdir -p tmp && echo a b > $@

out.txt: tmp/n.txt
	echo $(word 2,$(shell cat tmp/n.txt)) > $@
