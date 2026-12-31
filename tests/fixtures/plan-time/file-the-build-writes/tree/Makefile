# A line reads what a file holds by then: between backticks when it runs, by `$(shell …)`
# when its recipe starts, and in an immediate assignment when the build starts.
PIN := $(shell cat pin.txt)
LATER = $(shell cat later.txt)

plain.txt:
	echo a > name.txt
	echo `cat name.txt` > $@

one-line.txt:
	echo a > name1.txt && echo `cat name1.txt` > $@

scripted.out.txt:
	./write.sh
	echo `cat scripted.txt` > $@

shell-first.txt:
	echo written > shell.txt
	echo $(shell cat shell.txt) > $@
	echo `cat shell.txt` >> $@

lazy.txt:
	echo written > later.txt
	echo $(LATER) > $@

immediate.txt: pin-moved.txt
	echo $(PIN) > $@

pin-moved.txt:
	echo moved > pin.txt
	echo done > $@

another.txt: maker.txt
	echo `cat maker.side.txt` > $@

another-shell.txt: maker.txt
	echo $(shell cat maker.side.txt) > $@

maker.txt:
	echo beside > maker.side.txt
	echo done > $@

stamped.ofn: a.ofn
	echo 2.0 > stamp.txt
	robot annotate -i a.ofn --version-iri http://example.org/`cat stamp.txt`/a.owl -o $@

stamped-info.ofn: a.ofn
	echo 3.0 > stamp2.txt
	robot annotate -i a.ofn --annotation owl:versionInfo `cat stamp2.txt` -o $@

path.txt:
	echo a.ofn > path.name.txt
	cp `cat path.name.txt` $@

input.ofn: a.ofn
	echo a.ofn > input.name.txt
	robot merge -i `cat input.name.txt` -o $@

tested.txt:
	echo yes > tested.name.txt
	if [ "`cat tested.name.txt`" = yes ]; then echo it is > $@; fi

awkward.txt:
	echo "a;b  *.rq 'c' \"d\" \$$HOME" > awkward.name.txt
	echo `cat awkward.name.txt` > $@
	echo "`cat awkward.name.txt`" >> $@

lines.txt:
	printf 'one\n\n  two  \nthree\n\n' > lines.name.txt
	echo `cat lines.name.txt` > $@
	echo "`cat lines.name.txt`" >> $@

twice.txt:
	echo first > twice.name.txt
	echo `cat twice.name.txt` > $@
	echo second > twice.name.txt
	echo `cat twice.name.txt` >> $@

between.out.txt:
	echo `cat between.txt` > $@
	echo rewritten > between.txt
	echo `cat between.txt` >> $@

tolerated.txt:
	echo a > tolerated.name.txt
	echo `cat tolerated.name.txt` > $@ || true

ignored.txt:
	echo a > ignored.name.txt
	-echo `cat ignored.name.txt` > $@

piped.txt:
	echo b a > piped.name.txt
	echo `cat piped.name.txt` | tr a c > $@
