# An import module is made where a target of the release that needs it lists it: after
# what stands before it, and not at all where that fails.
IMPORTS = a b c
ASSETS = module-second.owl module-between.owl module-behind.owl

out.txt: a.txt
	-$(MAKE) module-second.owl
	$(MAKE) module-between.owl module-behind.owl
	cp a.txt $@

all: $(ASSETS)

# imports/a_import.owl is not made.
module-second.owl: fails.txt imports/a_import.owl
	cp a.txt $@

module-between.owl: before.txt imports/b_import.owl after.txt
	echo $@ >> order.log
	cp a.txt $@

module-behind.owl: needs-one.txt imports/b_import.owl
	echo $@ >> order.log
	cp a.txt $@

needs-one.txt: imports/c_import.owl
	echo $@ >> order.log
	cp a.txt $@

before.txt after.txt: a.txt
	echo $@ >> order.log
	cp a.txt $@

fails.txt:
	test -f nowhere

.PRECIOUS: mirror/%.owl
imports/%_import.owl: mirror/%.owl
	echo $@ >> order.log
	mkdir -p imports && cp $< $@

mirror/%.owl: %.ofn
	echo $@ >> order.log
	mkdir -p mirror && cp $< $@
