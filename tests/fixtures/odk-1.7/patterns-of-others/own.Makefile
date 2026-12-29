# The product is made from the edit file alone, and the terms of the patterns are no part of it.
$(ONT).owl: $(SRC)
	$(ROBOT) merge -i $< -o $@

# What stands in the documentation is made again when the configuration changes.
docs.md: $(ONT)-odk.yaml
	echo "documented" > $@
