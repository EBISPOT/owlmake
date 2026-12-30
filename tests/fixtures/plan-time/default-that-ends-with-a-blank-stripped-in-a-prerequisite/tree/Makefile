# The default ends with a blank, which `strip` takes off: the build needs `0.txt`.
V ?= 0 # none
all: out.txt $(strip $(V)).txt
out.txt:
	echo "v=$(strip $(V))." > $@
0 .txt 0.txt 1.txt:
	echo $@ > $@
