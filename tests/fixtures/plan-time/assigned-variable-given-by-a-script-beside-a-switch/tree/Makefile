all: out.txt

PARTS = a.txt
BRI = true

ifeq ($(BRI),true)
BRIDGES = bridge.txt
bridge.txt:
	echo bridge > $@
endif

out.txt: $(PARTS) $(BRIDGES)
	cat $^ > $@

%.txt: %.in
	cp $< $@
