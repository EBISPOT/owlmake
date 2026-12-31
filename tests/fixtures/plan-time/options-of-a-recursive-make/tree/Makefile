all: after.txt before.txt together.txt long.txt jobs.txt going-on.txt again.txt
	cat again.log > $@

# `kept.txt` is there already, and `-B` has it made again.
kept.txt:
	echo $(BY) > $@

after.txt:
	$(MAKE) kept.txt BY=after -B
	cp kept.txt $@

before.txt: after.txt
	$(MAKE) -B kept.txt BY=before
	cp kept.txt $@

together.txt: before.txt
	$(MAKE) kept.txt -sB BY=together
	cp kept.txt $@

long.txt: together.txt
	$(MAKE) kept.txt --always-make --no-print-directory BY=long
	cp kept.txt $@

jobs.txt: long.txt
	$(MAKE) kept.txt -j 2 -B BY=jobs
	cp kept.txt $@

# `-k` makes what does not need the target that fails.
going-on.txt:
	-$(MAKE) fails.txt beside.txt -k
	cp beside.txt $@

fails.txt:
	false

beside.txt:
	echo beside > $@

# A recipe that is one such line, and nothing else.
again.txt:
	$(MAKE) logged.txt -B

logged.txt:
	echo again > again.log
	touch $@ again.txt
