# The rule of a name stands under a switch that is off by default, and what needs the name
# stands outside. With the switch off nothing makes the name, so what needs it fails, unless a
# line outside the switch says that the name is phony. So it is for a mirror that needs the
# name that fetches it, for a module, for a file and for one on the way to another.
MIR = false
FULL = false
IMPORTS = a b c
MIRRORDIR = mirror
TMPDIR = tmp

out.txt:
	$(MAKE) mirror/a.owl || echo "nothing makes mirror-a" >> runs.txt
	$(MAKE) mirror/b.owl
	$(MAKE) imports/c_import.owl || echo "nothing makes terms" >> runs.txt
	$(MAKE) file.txt || echo "nothing makes stamp" >> runs.txt
	$(MAKE) kept.txt || echo "nothing makes stamp for an order-only need" >> runs.txt
	$(MAKE) far.end || echo "nothing makes stamp for one on the way" >> runs.txt
	$(MAKE) noted.txt
	ls mirror imports > $@
	$(MAKE) MIR=true FULL=true mirror/a.owl mirror/b.owl imports/c_import.owl file.txt kept.txt far.end noted.txt
	cat mirror/a.owl mirror/b.owl imports/c_import.owl file.txt kept.txt far.end noted.txt runs.txt >> $@

.PHONY: mirror-b noted
ifeq ($(MIR),true)
.PHONY: mirror-a
mirror-a:
	echo "fetched a" >> runs.txt
	cp up.ofn $(TMPDIR)/mirror-a.owl
mirror-b:
	echo "fetched b" >> runs.txt
endif
$(MIRRORDIR)/a.owl: mirror-a
	echo "mirror a" >> runs.txt
	cp up.ofn $@
$(MIRRORDIR)/b.owl: mirror-b
	echo "mirror b" >> runs.txt
	cp up.ofn $@
$(MIRRORDIR)/c.owl: up.ofn
	cp $< $@

ifeq ($(FULL),true)
.PHONY: terms stamp
terms stamp noted:
	echo "$@" >> runs.txt
endif
imports/c_import.owl: $(MIRRORDIR)/c.owl terms
	echo "module" >> runs.txt
	cp $< $@
file.txt: stamp
	echo "file" >> runs.txt
	echo "a file" > $@
kept.txt: up.ofn | stamp
	echo "kept" >> runs.txt
	cp $< $@
noted.txt: noted
	echo "noted.txt" >> runs.txt
	echo "a note" > $@
far.end: far.mid
	cp $< $@
%.mid: %.src stamp
	cp $< $@
