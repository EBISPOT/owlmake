ODK_VERSION_MAKEFILE = v1.7

# A recipe leaves files that only patterns name: is each on the way to another and no
# more, or a file like any other, made again where it is older than what it is made from,
# and kept?
.PHONY: early all

early:
	echo early >> runs.txt
	touch -d '10 minutes ago' old.src new.src parts/old.src there.src behind.src
	echo early > old.mid
	echo early > new.mid
	echo early > parts/old.mid
	touch -d '1 hour ago' old.mid parts/old.mid there.mid behind.mid
	touch old.end parts/old.end there.end behind.last

all: old.end new.end parts/old.end there.end behind.last

%.mid: %.src
	echo $@ >> runs.txt
	cat $< > $@
%.end: %.mid
	echo $@ >> runs.txt
	cat $< > $@

# Behind one that is missing, too.
%.next: %.mid
	echo $@ >> runs.txt
	cat $< > $@
%.last: %.next
	echo $@ >> runs.txt
	cat $< > $@
