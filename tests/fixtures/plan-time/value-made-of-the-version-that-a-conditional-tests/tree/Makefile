# A recipe gives F a value that a conditional compares with a text made of the version, so
# that what is built under it is another thing for each version. No plan states that.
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
