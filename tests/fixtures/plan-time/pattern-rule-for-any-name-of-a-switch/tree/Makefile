# Under `GEN` a rule makes any name from a file of that name and `.gen`. A target with a
# rule of its own that has no recipe is that rule alone where there is no such file.
GEN = false
all: a.txt b.txt c.txt

ifeq ($(GEN),true)
%: %.gen
	cat $^ > $@
endif

a.txt.gen:
	echo made > $@

b.txt: word.txt

c.txt: word.txt
	echo of its own > $@
