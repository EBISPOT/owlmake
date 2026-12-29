TABLE = NOFILE
EDIT = edit.ofn
ROBOT = robot

.PHONY: merge_template
merge_template: $(TABLE) | tmp
	$(ROBOT) template --merge-before --input $(EDIT) --template $< --output tmp/new.ofn && mv tmp/new.ofn $(EDIT)
	echo "merged $< of $^" >> merged.txt
tmp:
	mkdir -p $@
