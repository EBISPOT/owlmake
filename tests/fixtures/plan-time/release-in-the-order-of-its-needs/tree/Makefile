# A target of the release makes what it needs in the order it lists it, another target
# of the release among them. So nothing that stands after one that fails is made, and a
# target that was not there when its turn came is made whatever a recipe wrote under its
# name on the way.
ASSETS = first.owl second.owl stops.owl goes-on.owl beside.owl named.owl over-a-group.owl

out.txt: a.txt
	$(MAKE) second.owl
	-$(MAKE) stops.owl
	-$(MAKE) -k goes-on.owl
	$(MAKE) beside.owl
	$(MAKE) named.owl
	$(MAKE) over-a-group.owl over-a-group.txt
	-$(MAKE) reads-a-group.owl
	cp a.txt $@

all: $(ASSETS)

# before.txt, then first.owl, then after.txt.
second.owl: before.txt first.owl after.txt
	echo $@ >> order.log
	cp a.txt $@

first.owl before.txt after.txt: a.txt
	echo $@ >> order.log
	cp a.txt $@

# never.owl is a target of the release too, and is not made.
stops.owl: fails.txt never.owl
	cp a.txt $@

goes-on.owl: fails.txt made.owl
	cp a.txt $@

ASSETS += never.owl made.owl
never.owl made.owl: a.txt
	cp a.txt $@

fails.txt:
	test -f nowhere

# writer.txt leaves a file of the name beside.owl, which is made all the same.
beside.owl: writer.txt
	echo $@ >> order.log
	cat a.txt a.txt > $@

writer.txt: a.txt
	cp a.txt $@
	cp a.txt beside.owl

# A phony name is looked at no further for a file of that name.
.PHONY: named.txt
named.owl: named.txt
	cp named.txt $@

named.txt:
	echo $@ >> order.log

# A rule with no recipe leaves no file, and what needs it is made all the same. A recipe
# that reads the file fails.
over-a-group.owl: group.owl a.txt
	cp a.txt $@

over-a-group.txt: group.txt a.txt
	cat $^ > $@ || true

reads-a-group.owl: group.owl
	cp $< $@

group.owl group.txt: a.txt
