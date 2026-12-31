F = a
ifeq ($(F),b)
sub.txt: in.txt
	cat $< > $@
else
other.txt: in.txt
	echo "$(F)" | cat - $< > $@
endif

out.txt: other.txt
	$(MAKE) sub.txt F=b
	cat sub.txt $< > $@
