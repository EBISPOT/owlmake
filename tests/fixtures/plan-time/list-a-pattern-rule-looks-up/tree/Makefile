LIST_a =
ALL =
checked.txt: $(LIST_a)
	echo "checked $^" > $@
%.said:
	echo "$* has $(LIST_$*)" > $@
%.up: $(ALL)
	echo "$(subst _,:,$*) from $^" > $@
