# The rules that fetch the mirrors stand under MIR. Outside it a rule says what each needs and
# gives no recipe, so with MIR off that is made and the mirror is taken as it stands. That of
# `b` is not there, so its module fails, and `c` needs a file that has to be made before it.
MIR = true
IMPORTS = a b c

out.txt:
	$(MAKE) MIR=false imports/a_import.owl
	$(MAKE) MIR=false mirror/b.owl
	$(MAKE) MIR=false imports/b_import.owl || echo "no mirror of b" >> runs.txt
	$(MAKE) MIR=false mirror/c.owl
	ls imports mirror > $@
	$(MAKE) imports/a_import.owl imports/b_import.owl imports/c_import.owl
	cat imports/a_import.owl imports/b_import.owl imports/c_import.owl runs.txt >> $@

imports/%_import.owl: mirror/%.owl
	cat $< > $@
	echo "made $@" >> runs.txt
.PRECIOUS: imports/%_import.owl

.PHONY: fetch
fetch:
	echo "fetch" >> runs.txt
noted.txt: up.ofn
	echo "noted" >> runs.txt
	touch $@
mirror/a.owl mirror/b.owl: fetch
mirror/c.owl: | noted.txt

ifeq ($(MIR),true)
mirror/a.owl mirror/b.owl mirror/c.owl: up.ofn
	cat $< > $@
	echo "made $@" >> runs.txt
endif
