# The value a run names is the default without the blank it ends with, of a variable that the
# other half of a conditional adds to.
KIND ?= other
ifeq ($(KIND),added)
N += 1
else
N ?= 1 # one
endif

all: file$(N).txt

file1.txt file1 .txt:
	echo "$@ [$(N)]" > $@
