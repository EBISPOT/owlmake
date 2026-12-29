# The rule of a mirror's own that is made from nothing leaves one that is there, whatever
# its recipe does: one that says the mirror is to be made another way, and one that runs a
# script. The mirror beside them is fetched in every build.
MIR = true
IMP = true
IMPORTS = c d s

out.txt: imports/c_import.owl imports/d_import.owl imports/s_import.owl
	$(MAKE) mirror/c.owl mirror/s.owl
	-$(MAKE) -B mirror/c.owl
	echo "# made again" >> runs.txt
	$(MAKE) -B mirror/s.owl
	cat $^ runs.txt > $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo made $@ >> runs.txt
.PRECIOUS: imports/%_import.owl

ifeq ($(MIR),true)
.PHONY: mirror-d
mirror-d:
	cat upstream.ofn > tmp/mirror-d.owl
	echo fetched d >> runs.txt
mirror/d.owl: mirror-d
	cp tmp/mirror-d.owl $@
	echo made $@ >> runs.txt
mirror/c.owl:
	@echo "no mirror is made for c" && exit 1
mirror/s.owl:
	sh get.sh s
.PRECIOUS: mirror/%.owl
endif
