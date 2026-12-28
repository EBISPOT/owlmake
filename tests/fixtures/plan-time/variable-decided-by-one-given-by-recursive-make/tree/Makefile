F = a
W = and
ifeq ($(F),b)
X = two
else ifeq ($(F),c)
X = three
else
X = one
endif
Y = $(X) $(W)

out.txt:
	$(MAKE) sub.txt F=b
	$(MAKE) other.txt F=c X=four
	cat sub.txt other.txt > $@
	echo $(Y) >> $@

sub.txt other.txt:
	echo $(Y) > $@
