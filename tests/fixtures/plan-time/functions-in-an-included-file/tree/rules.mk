made.txt: $(if $(NOT_SET),other.txt,words.txt)
	echo "$(or $(shell cat flag.txt),no flag) for $(if $(WHO),$(WHO),nobody)" > $@
	echo "$(foreach name,$(NAMES),$(call tag,$(name),$(words $(NAMES)))) $(basename $@)" >> $@
	cat $< >> $@
