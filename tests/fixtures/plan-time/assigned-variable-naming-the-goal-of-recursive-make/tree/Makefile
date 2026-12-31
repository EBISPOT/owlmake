FIRST = a.txt
$(FIRST):
	echo "$@" > $@
out.txt:
	$(MAKE) FIRST=b.txt
	cat b.txt > $@
