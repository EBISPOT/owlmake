CLEANFILES = a.tmp
out.txt:
	rm -f $(CLEANFILES)
	echo "left: $$(cat a.tmp b.tmp 2>/dev/null)" > $@
