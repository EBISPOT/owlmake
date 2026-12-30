# A recipe gives `X` a value a line reads at once, and which rule reads that is for the run to
# say.
X := deep
N := <$(X)>
out.txt:
	$(MAKE) d2 X=1
	cat d2 > $@
ifeq ($(Y),1)
d2:
	echo "one X=$(X) N=$(N)" > $@
else
d2:
	echo "deep X=$(X) N=$(N)" > $@
endif
