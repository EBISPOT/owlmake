# A variable that is what a command prints as the build starts has the value a command
# line gives it wherever a line reads it, and the command runs all the same.
TAG := $(shell echo ran >> runs.txt; cat tag.txt)
FROM := http://example.org/releases/$(TAG)/x.owl
KIND != echo plain
# One capture is both of these, and another is the names of files a rule needs: a plan gives
# neither another value, and a run that does is refused.
ONE := $(shell echo same)
TWO := $(shell echo same)
PARTS != ls parts/*.txt
SAID = tag $(TAG), kind $(KIND)

all: out.txt
out.txt: a.txt $(PARTS) sub.txt
	echo "$(SAID)" > $@
	echo '$(FROM)' $(TAG) >> $@
	if [ $(TAG) = v1 ]; then echo first >> $@; else echo another >> $@; fi
	echo "in the environment: $$TAG $$KIND" >> $@
	echo "$(ONE) $(TWO)" >> $@
	cat $^ >> $@
sub.txt:
	$(MAKE) inner.txt
	$(MAKE) inner.txt TAG=v3
	mv inner.txt $@
inner.txt: FORCE
	echo "inner $(TAG) $(KIND)" >> $@
FORCE:
fetched.owl:
	wget "$(FROM)" -O $@
