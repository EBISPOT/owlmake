# A rule says what a file needs and has no recipe, and what it needs writes the file. The file
# is then as old to the rest of the run as it was when its turn came, so what is made from it
# is made again by the next run. So it is for a mirror with the mirrors off, for a module and
# for any other file. One that was not there is new to all that needs it.
MIR = true
IMPORTS = a b

out.txt:
	echo old > mirror/a.owl
	echo old > imports/b_import.owl
	echo old > file.txt
	for file in imports/a_import.owl b.txt c.txt; do echo old > $$file; done
	echo "first" >> runs.txt
	$(MAKE) MIR=false imports/a_import.owl b.txt c.txt new.txt
	echo "second" >> runs.txt
	$(MAKE) MIR=false imports/a_import.owl b.txt c.txt new.txt
	cat imports/a_import.owl b.txt c.txt new.txt runs.txt > $@

.PHONY: write-a write-b write-file write-there
write-a:
	if [ -f put-a ]; then true; else echo "writes a" >> runs.txt; touch put-a; cp up.ofn mirror/a.owl; fi
write-b:
	if [ -f put-b ]; then true; else echo "writes b" >> runs.txt; touch put-b; cp up.ofn imports/b_import.owl; fi
write-file:
	if [ -f put-file ]; then true; else echo "writes file" >> runs.txt; touch put-file; cp up.ofn file.txt; fi
write-there:
	if [ -f there.txt ]; then true; else echo "writes there" >> runs.txt; cp up.ofn there.txt; fi

ifeq ($(MIR),true)
mirror/a.owl: up.ofn
	cp $< $@
else
mirror/a.owl: write-a
endif
imports/a_import.owl: mirror/a.owl
	cp $< $@
	echo "module" >> runs.txt
imports/b_import.owl: write-b
b.txt: imports/b_import.owl
	cp $< $@
	echo "$@" >> runs.txt
file.txt: write-file
c.txt: file.txt
	cp $< $@
	echo "$@" >> runs.txt
there.txt: write-there
new.txt: there.txt
	cp $< $@
	echo "$@" >> runs.txt
