X ?= z
ifneq ($(X),a)
V := 1
else
V ?= 2
endif
all: $(V).txt
1.txt 2.txt 3.txt:
	echo $@ > $@
