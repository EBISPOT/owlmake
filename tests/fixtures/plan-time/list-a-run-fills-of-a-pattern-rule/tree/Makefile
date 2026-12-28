.SECONDEXPANSION:
TSV =
checked.txt: $(TSV)
	echo "$< of $^" > $@
parts.txt: $(PARTS_a_b)
	echo "parts: $^" > $@
%.up: $$(PARTS_$$*)
	echo "$(subst _,:,$*) from $^" > $@
