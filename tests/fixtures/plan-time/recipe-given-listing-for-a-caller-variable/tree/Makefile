ALL_TSV_FILES = $(wildcard data/*.tsv)
MODE = loose

# Nothing assigns TSV or NAME: a run gives them, or a recipe does.
validate-tsv: $(TSV)
	for FILE in $^ ; do echo "checked $$FILE $(MODE)" >> checked.txt ; done

first-tsv: $(TSV)
	echo "first $<" >> checked.txt

named: lists/$(NAME).txt
	echo "$(NAME) by $(WHO):" >> checked.txt
	cat $< >> checked.txt

out.txt: $(ALL_TSV_FILES)
	$(MAKE) validate-tsv TSV="$^"
	$(MAKE) first-tsv TSV="$^" MODE=strict
	$(MAKE) validate-tsv TSV="$^" MODE=strict
	$(MAKE) validate-tsv TSV=
	$(MAKE) named NAME=one WHO=recipe
	cat checked.txt > $@
