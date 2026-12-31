# The value of GAP ends with a blank because EMPTY is empty, and WIDE has that inside. A
# recipe hands WIDE on as it is, to a make that builds with the same value.
EMPTY =
GAP = a $(EMPTY)
WIDE = $(GAP) x
out.txt:
	$(MAKE) handed.txt WIDE="$(WIDE)"
	cat handed.txt > $@
	echo "[$(WIDE)] [$(GAP)]" >> $@
handed.txt:
	echo "[$(subst a,A,$(WIDE))]" > $@
