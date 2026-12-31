# What a function makes of the day a run names, and of its version.
TODAY ?= $(shell date +%Y-%m-%d)
VERSION = v$(TODAY)
all: replaced.txt around.txt command.txt

replaced.txt:
	echo "$(subst -,,$(TODAY)) $(subst -,/,$(VERSION))" > $@
	echo '$(subst v,& it.s ,$(VERSION))' >> $@

around.txt:
	echo "$(addprefix releases/,$(TODAY)) $(words $(TODAY) x) $(firstword $(VERSION) x)" > $@
	echo "$(subst .owl,.obo,r/$(VERSION)/x.owl) $(basename x-$(TODAY).owl) $(TODAY:%=on-%)" >> $@

command.txt:
	for f in $(subst -,_,$(TODAY)) b; do echo $$f; done > $@
