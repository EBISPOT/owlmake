MIR = true
IMP = true
PAT = false
BRI = false

out.txt: mirrors.txt imports.txt products.txt bridges.txt imports/x.txt
	cat $^ > $@

# Made from a mirror nothing fetches, so an ordinary build cuts it once.
imports/x.txt: mirror/x.txt
	mkdir -p imports
	cat $< > $@

ifeq ($(MIR),true)
mirrors.txt:
	echo "mirrors made" > $@
else
mirrors.txt:
	echo "mirrors kept" > $@
endif

ifeq ($(IMP),true)
imports.txt:
	echo "imports made" > $@
else
imports.txt:
	echo "imports kept" > $@
endif

ifeq ($(PAT),true)
products.txt:
	echo "products made" > $@
else
products.txt:
	echo "products kept" > $@
endif

ifeq ($(BRI),true)
bridges.txt:
	echo "bridges made" > $@
else
bridges.txt:
	echo "bridges kept" > $@
endif
