# Each of the files one run of a recipe makes together is out of date by its own file, and by
# what any of them needs. The recipe runs for the first that is, and the others are made then.
out.txt:
	$(MAKE) a.txt e.txt
	echo "# one of each two is gone" >> runs.txt
	rm b.txt f.txt
	$(MAKE) a.txt e.txt
	$(MAKE) a.txt b.txt
	$(MAKE) e.txt f.txt
	echo "# all of them again" >> runs.txt
	$(MAKE) -B e.txt f.txt b.txt a.txt
	cat runs.txt > $@

a.txt b.txt &: c.txt
	echo "a run for $@, made from $^" >> runs.txt
	echo a > a.txt; echo b > b.txt
b.txt: d.txt
d.txt:
	echo d > $@
	echo made $@ >> runs.txt

e.txt f.txt &: a.txt
	echo "one run for two" >> runs.txt
	echo e > e.txt; echo f > f.txt
