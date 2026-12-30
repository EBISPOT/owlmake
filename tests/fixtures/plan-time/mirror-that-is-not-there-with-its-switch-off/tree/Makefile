# The rule of the mirror of `a` stands under MIR, so with MIR off nothing makes the mirror,
# though what fetches it asks for IMP as it runs. That of `b` stands whatever MIR is and asks
# for it, as that of `c` does by the name that fetches it: with MIR off each goes to its end
# and leaves no mirror, and what `c` writes besides is written in every run.
IMP = true
MIR = true
IMPORTS = a b c
TMPDIR = tmp
MIRRORDIR = mirror

out.txt:
	$(MAKE) MIR=false mirror/a.owl || echo "nothing makes the mirror of a" >> runs.txt
	$(MAKE) MIR=false mirror/b.owl
	echo "that of b does nothing" >> runs.txt
	$(MAKE) MIR=false mirror/c.owl
	echo "that of c does nothing" >> runs.txt
	ls mirror > $@
	$(MAKE) mirror/a.owl mirror/b.owl mirror/c.owl
	$(MAKE) MIR=false mirror/c.owl
	cat mirror/a.owl mirror/b.owl mirror/c.owl runs.txt >> $@

imports/%_import.owl: mirror/%.owl
	cp $< $@

.PHONY: mirror-a mirror-c
mirror-a:
	if [ $(IMP) = true ]; then cp up.ofn $(TMPDIR)/mirror-a.owl; fi
ifeq ($(MIR),true)
$(MIRRORDIR)/a.owl: mirror-a
	cp $(TMPDIR)/mirror-a.owl $@
endif

$(MIRRORDIR)/b.owl: up.ofn
	if [ $(MIR) = true ]; then cp $< $@; fi

mirror-c:
	if [ $(MIR) = true ] && [ $(IMP) = true ]; then cp up.ofn $(TMPDIR)/mirror-c.owl; fi
	echo "looked at c" >> runs.txt
$(MIRRORDIR)/c.owl: mirror-c
	if [ -f $(TMPDIR)/mirror-c.owl ]; then if cmp -s $(TMPDIR)/mirror-c.owl $@ ; then echo "Mirror identical, ignoring."; else echo "Mirrors different, updating." && cp $(TMPDIR)/mirror-c.owl $@; fi; fi
