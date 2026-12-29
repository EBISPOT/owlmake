# The line has a second colon before anything is expanded again, as `x: %.o: %.c` has one.
.SECONDEXPANSION:
Y = a.txt
out.txt: $$(Y:a.txt=b.txt)
	cat $^ > $@
