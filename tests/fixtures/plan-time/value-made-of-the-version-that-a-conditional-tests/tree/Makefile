# A recipe gives F a text made of the version, and a conditional compares it with the same text:
# the two are alike whatever version a run gives, and F alone is the text of no version.
VERSION = 3
F = a

ifeq ($(F),v$(VERSION))
X = two
else
X = one
endif

out.txt: sub.txt
	cp $< $@

again.txt:
	$(MAKE) sub.txt F=v$(VERSION)
	cp sub.txt $@

sub.txt:
	echo $(X) > $@
