# A recipe gives `X` a value that a conditional tells from neither half, and a recipe writes.
X := deep
out.txt:
	$(MAKE) d1 X=2
	cat d1 > $@
ifeq ($(X),1)
d1:
	echo "one $(X)" > $@
else
d1:
	echo "other $(X)" > $@
endif
