S = true
X ?= z
ifeq ($(X),a)
ifeq ($(S),true)
V = 1
else
V = 2
endif
else
V = 3
endif
all: out.txt $(V).txt
out.txt:
	echo "v=$(V)" > $@
1.txt 2.txt 3.txt:
	echo $@ > $@
