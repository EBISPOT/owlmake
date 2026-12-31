# A `merge` given each file of a listing with `-i` opens the first and merges
# the others into it.
PARTS := $(wildcard parts/*.ofn)
NONE = $(wildcard none/*.ofn)

first-line.ofn: $(wildcard parts/*.ofn)
	robot merge $(patsubst %,-i %,$^) -o $@

later-line.ofn: $(PARTS)
	touch later-line.txt
	robot merge $(patsubst %,-i %,$^) -o $@

later-command.ofn: $(PARTS)
	touch later-command.txt && robot merge $(addprefix -i ,$^) -o $@

in-a-branch.ofn: $(PARTS)
	if [ -d parts ]; then robot merge $(patsubst %,-i %,$^) -o $@; fi

tolerated.ofn: $(PARTS)
	robot merge $(patsubst %,-i %,$^) -o $@ || true

no-prerequisites.ofn:
	robot merge $(foreach part,$(PARTS),-i $(part)) -o $@

# A listing that names no file gives the command none.
none-listed.ofn:
	robot merge $(foreach part,$(NONE),-i $(part)) -i base.ofn -o $@

none-listed-later.ofn: base.ofn
	touch none-listed-later.txt && robot merge $(foreach part,$(NONE),-i $(part)) -i base.ofn -o $@

# A pattern rule's recipe, over files that a rule of the target's own lists.
listed.merged.ofn: $(PARTS)
%.merged.ofn:
	robot merge $(patsubst %,-i %,$^) -o $@
