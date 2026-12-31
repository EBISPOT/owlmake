IMP = true
MIR = true
PAT = true
BRI = true

out.txt:
	$(MAKE) said.txt
	mv said.txt as-given.txt
	$(MAKE) IMP=true said.txt
	mv said.txt imports-made.txt
	$(MAKE) MIR=true through-another.txt
	cat as-given.txt imports-made.txt through-another.txt > $@

through-another.txt:
	$(MAKE) said.txt
	mv said.txt $@

said.txt: imports.txt mirrors.txt products.txt bridges.txt
	cat imports.txt mirrors.txt products.txt bridges.txt > $@
	rm imports.txt mirrors.txt products.txt bridges.txt

ifeq ($(IMP),true)
imports.txt:
	echo "imports made" > $@
else
imports.txt:
	echo "imports kept" > $@
endif

ifeq ($(MIR),true)
mirrors.txt:
	echo "mirrors made" > $@
else
mirrors.txt:
	echo "mirrors kept" > $@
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
