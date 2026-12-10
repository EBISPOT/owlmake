all: a.txt b.txt

a.txt b.txt: v.txt
	echo "$(shell touch ran-in-multi-target.txt; head -1 v.txt)" > a.txt
	cp a.txt b.txt

out.txt: a.txt b.txt
	cat a.txt b.txt > $@
