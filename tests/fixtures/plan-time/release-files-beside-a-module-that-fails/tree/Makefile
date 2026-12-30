# With two jobs, a file of the release that needs no import module is made while a module that
# fails is, and so is what else a file that needs the module is made from. What needs the
# module is not made. A module whose rule names another has that one made first.
ONT = x
IMPORTS = a b c
ASSETS = needs-a.owl needs-none.owl needs-one-that-needs-a.owl needs-c.owl
RELEASE_ASSETS = $(ASSETS)

out.txt:
	-sh two-jobs.sh needs-a.owl needs-none.owl
	echo "# without -k" > $@
	ls *.owl *.txt imports >> $@
	rm -f needs-none.owl beside.txt
	-sh two-jobs.sh -k needs-one-that-needs-a.owl needs-a.owl needs-none.owl
	echo "# under -k" >> $@
	ls *.owl *.txt imports >> $@
	$(MAKE) needs-c.owl
	cat needs-c.owl imports/b_import.owl >> $@

needs-a.owl: src.txt beside.txt imports/a_import.owl
	cat $^ > $@
needs-one-that-needs-a.owl: on-the-way.txt
	cat $^ > $@
on-the-way.txt: imports/a_import.owl
	cat $^ > $@
needs-none.owl beside.txt: src.txt
	cat $^ > $@
needs-c.owl: src.txt imports/c_import.owl
	cat $^ > $@

imports/a_import.owl: mirror/a.owl
	sleep 2
	false
	cat $< > $@
imports/b_import.owl: mirror/b.owl
	cat $< > $@
imports/c_import.owl: mirror/c.owl imports/b_import.owl
	cat $< > $@
