F = x
ifeq ($(F),b)
V = 1
else
V = 2
endif
all: out.txt $(V).txt
out.txt:
	echo "v=$(V)" > $@
sub:
	$(MAKE) all F=b
1.txt 2.txt 3.txt:
	echo $@ > $@
