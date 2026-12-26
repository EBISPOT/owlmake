# A target of the release that needs a file no rule makes fails when its turn comes: what
# stands before it is made, and with -k all that does not need it.
ASSETS = first.owl lacks.owl last.owl kept-first.owl kept-lacks.owl kept-last.owl

out.txt: a.txt
	-$(MAKE) first.owl lacks.owl last.owl
	-$(MAKE) -k kept-first.owl kept-lacks.owl kept-last.owl
	cp a.txt $@

all: $(ASSETS)

first.owl last.owl kept-first.owl kept-last.owl: a.txt
	cp a.txt $@

lacks.owl: before.txt nowhere.txt after.txt
	cp a.txt $@

kept-lacks.owl: nowhere.txt kept-after.txt
	cp a.txt $@

before.txt after.txt kept-after.txt: a.txt
	cp a.txt $@
