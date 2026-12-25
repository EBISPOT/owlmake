# A prerequisite with a wildcard is each file there is of its names.
TEXTS = src/*.txt
all: joined.txt k.out order.txt folder.txt

joined.txt: k.in $(TEXTS)
	cat $^ > $@
	echo "[$^] [$<]" >> $@

%.out: %.in src/*.txt
	cat $^ > $@

order.txt: k.in | src/*.txt
	echo "[$^] [$|]" > $@

# It names folders too.
folder.txt: parts/*
	echo "[$^]" > $@

# One that names no file is a file of that name, which nothing here makes.
none.txt: src/*.none
	echo "$^" > $@
