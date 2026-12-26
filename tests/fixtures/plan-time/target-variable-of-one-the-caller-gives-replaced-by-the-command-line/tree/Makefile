PLAIN ?= mild
alone.txt: ONLY = here
alone.txt:
	echo "alone.txt [$(ONLY)]" > $@
beside.txt:
	echo "beside.txt [$(ONLY)]" > $@
own.txt: PLAIN = strong
own.txt:
	echo "own.txt [$(PLAIN)]" > $@
other.txt:
	echo "other.txt [$(PLAIN)]" > $@
out.txt: alone.txt beside.txt own.txt other.txt
	cat alone.txt beside.txt own.txt other.txt > $@
