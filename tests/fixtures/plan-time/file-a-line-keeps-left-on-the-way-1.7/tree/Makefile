ODK_VERSION_MAKEFILE = v1.7
# A recipe leaves old files that pattern rules make and that a line names as well. Each is on
# the way to another while it is there too, so none is a reason to make the other again:
# `.SECONDARY` says so of one that is precious besides, by its own name or by a pattern, and
# `.INTERMEDIATE` of those made from the files of a pattern.
.PHONY: early all
.SECONDARY: named.mid of-a-pattern.kept
.PRECIOUS: named.mid %.kept
.INTERMEDIATE: $(patsubst %.src,%.low,$(wildcard some/*.src))

early:
	echo early >> runs.txt
	touch -d '10 minutes ago' named.src of-a-pattern.src alone.src some/one.src some/two.src
	echo early > named.mid
	echo early > of-a-pattern.kept
	echo early > alone.kept
	echo early > some/one.low
	touch -d '1 hour ago' named.mid of-a-pattern.kept alone.kept some/one.low
	touch named.end of-a-pattern.last alone.last some/one.out

all: named.end of-a-pattern.last alone.last some/one.out some/two.out

%.mid: %.src
	echo $@ >> runs.txt
	cat $< > $@
%.next: %.mid
	echo $@ >> runs.txt
	cat $< > $@
%.end: %.next
	echo $@ >> runs.txt
	cat $< > $@
%.kept: %.src
	echo $@ >> runs.txt
	cat $< > $@
%.then: %.kept
	echo $@ >> runs.txt
	cat $< > $@
%.last: %.then
	echo $@ >> runs.txt
	cat $< > $@
%.low: %.src
	echo $@ >> runs.txt
	cat $< > $@
%.high: %.low
	echo $@ >> runs.txt
	cat $< > $@
%.out: %.high
	echo $@ >> runs.txt
	cat $< > $@
