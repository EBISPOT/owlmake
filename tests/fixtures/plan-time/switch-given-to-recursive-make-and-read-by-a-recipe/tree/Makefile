# No conditional reads IMP: the recipe of `rel` and the script it runs have it
# from the command line of the make that builds `rel`.
rel_fast:
	$(MAKE) rel IMP=false

rel: module.txt
	echo "rel $$IMP" > rel.txt
	sh said.sh > said.txt

module.txt:
	echo "module $${IMP:-unset}" > $@

.PHONY: rel rel_fast
