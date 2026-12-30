# One variable names the table that three rules need: alone, as `$<`, and beside others. The
# ontology commands name it by its variable. A run may name another.
TABLE = tmp/table.tsv
EDIT = edit.ofn
ROBOT = robot

.PHONY: merge_template merge_obsolete
merge_template: $(TABLE)
	$(ROBOT) template --prefix "X: http://example.org/" --merge-before --input $(EDIT) --template $(TABLE) \
		--output new.ofn
	mv new.ofn $(EDIT)

tmp/table.tsv:
	mkdir -p tmp
	cp data/a.tsv $@

tmp/removed.txt: $(TABLE)
	mkdir -p tmp
	cut -f1 $< > $@

tmp/update.txt: tmp/removed.txt
	echo "without:" > $@
	cat $< >> $@

merge_obsolete: tmp/update.txt $(TABLE) tmp/removed.txt
	$(ROBOT) template --input $(EDIT) --template $(TABLE) --output obsolete.ofn
	cat $< > obsolete.txt
	echo "of $(TABLE)" >> obsolete.txt
