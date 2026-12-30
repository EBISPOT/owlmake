# The conditional asks only whether `V` has a value, and the prerequisite holds which one: a
# run that gives `V=1` needs another file.
X ?= z
ifeq ($(X),a)
V += 1
else
V ?= 2
endif
ifdef V
W = one
else
W = other
endif
all: out.txt $(V).txt
out.txt:
	echo "w=$(W)" > $@
1.txt 2.txt 3.txt .txt:
	echo $@ > $@
