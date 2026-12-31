# The colon in the value of N has no backslash before it, so what stands before it is read as
# the target pattern of a static pattern rule. GNU Make 4.3 and 4.4.1 stop there.
N = a:b
out.txt: $(N)
	cp $< $@
