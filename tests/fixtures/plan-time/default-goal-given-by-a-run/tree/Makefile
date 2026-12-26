.DEFAULT_GOAL := a.txt
a.txt:
	echo a > $@
b.txt: made.txt
	echo b > $@
	cat $< >> $@
made.txt:
	$(MAKE) -s inner.txt
	echo made > $@
inner.txt:
	echo inner > $@
