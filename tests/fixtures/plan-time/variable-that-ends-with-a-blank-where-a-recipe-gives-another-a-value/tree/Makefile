# `V` ends with a blank in the make that a recipe starts, and in no other.
F = x
ifeq ($(F),b)
V = 1 # and a blank
else
V = 1
endif
out.txt:
	$(MAKE) all F=b
	echo "v=$(V)." > $@
all: made.txt $(V).txt
made.txt:
	echo "v=$(V)." > $@
1 .txt 1.txt:
	echo $@ > $@
