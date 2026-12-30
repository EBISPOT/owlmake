# A make that is given several files reads one after the other, and they are one build. Two files
# of one name in two folders are two builds of the folder the make runs in.
out.txt: words.txt values.mk
	$(MAKE) -f values.mk -f rules.mk part.txt WHO=line
	$(MAKE) -f rules.mk -f values.mk
	$(MAKE) -f one/x.mk one.txt
	$(MAKE) -f two/x.mk two.txt
	$(MAKE) -f Makefile -f rules.mk beside.txt
	cat part.txt other.txt one.txt two.txt beside.txt > $@

# With another file beside it, the Makefile is named for what it says.
X = from the Makefile
beside.txt:
	echo "$(X), $(NOW)" > $@
