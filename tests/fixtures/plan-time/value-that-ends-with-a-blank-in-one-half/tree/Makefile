# One half gives `V` a value that ends with a blank, which a run that names it leaves out.
X ?= z
ifeq ($(X),a)
V = 1 # one
else
V = 2
endif

out.txt: $(V).in
	echo "[$(V)]" > $@

%.in:
	echo $@ > $@
