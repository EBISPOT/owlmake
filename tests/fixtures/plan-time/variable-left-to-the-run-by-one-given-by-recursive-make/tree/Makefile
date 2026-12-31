F = a
ifneq ($(F),b)
X = two
else
Y = three
endif

out.txt:
	$(MAKE) sub.txt F=b
	$(MAKE) other.txt F=b X=four Y=five
	cat sub.txt other.txt > $@
	echo "[$(X)] [$(Y)]" >> $@

sub.txt other.txt:
	echo "[$(X)] [$(Y)] [$$X]" > $@
