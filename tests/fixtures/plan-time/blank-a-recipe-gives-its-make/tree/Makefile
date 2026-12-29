# A recipe gives the make it starts a value that ends with a blank, which that build holds.
A = a # note
T = none

out.txt:
	$(MAKE) x.txt T="$(A)"
	cp x.txt $@

x.txt:
	echo "[$(subst a,b,$(T))]" > $@
