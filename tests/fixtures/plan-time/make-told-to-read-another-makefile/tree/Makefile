# A make that a recipe starts may be told to read another file (`-f`). That is a build of
# its own, in the directory it runs in.
WHO = main
.PHONY: all again

all: out.txt tools.txt deep/c.txt again
	echo $(WHO) > who.txt

# Made again when the rules of the other build change.
out.txt: in.txt sub.mk
	$(MAKE) -f sub.mk part.txt WHO=me
	cat part.txt in.txt > $@

# In a folder, among letters written together, and from a line a shell runs.
tools.txt: in.txt
	if [ -f in.txt ]; then $(MAKE) -sf tools/more.mk $@; fi

# In another directory, by two makes that say so in two ways.
deep/c.txt:
	cd deep && $(MAKE) -f ../shared.mk c.txt FOR=all
	$(MAKE) -C deep --file=../shared.mk d.txt FOR="$@"

# The target it makes when it is given none.
again:
	$(MAKE) --makefile sub.mk

side.txt:
	echo side of $(WHO) > $@
