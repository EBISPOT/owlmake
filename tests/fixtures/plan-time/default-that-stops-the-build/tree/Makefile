# A recipe that reads X in a run that gives it no value stops with the text. Every other builds.
X ?= $(error set X to one of $(ONES))
ONES = a b

out.txt: other.txt
	-$(MAKE) part.txt
	if [ -f part.txt ]; then echo made > $@; else echo stopped > $@; fi
	$(MAKE) part.txt p.md X=a
	cat part.txt p.md $< >> $@

part.txt:
	mkdir -p made
	echo "$(X)" > $@

other.txt:
	echo other > $@

%.md:
	echo "$* $(X)" > $@
