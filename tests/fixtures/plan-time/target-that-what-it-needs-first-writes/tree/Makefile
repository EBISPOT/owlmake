# What `a.txt` needs first writes it, in every run. Its recipe does not run while it is there, and
# it is as old to the rest of the run as it was when its turn came: what is made from it is made
# again by the next run.
m.txt: a.txt
	cp $< $@
	echo made $@ >> runs.txt

out.txt:
	echo old > a.txt
	echo old > m.txt
	touch -d '2 hours ago' a.txt
	touch -d '1 hour ago' m.txt
	$(MAKE) m.txt
	cat m.txt >> runs.txt
	$(MAKE) m.txt
	cat runs.txt a.txt m.txt > $@

a.txt: | write
	echo nothing wrote it > $@
	echo made $@ >> runs.txt

.PHONY: write
write:
	cat source.in > a.txt
	echo wrote a.txt >> runs.txt
