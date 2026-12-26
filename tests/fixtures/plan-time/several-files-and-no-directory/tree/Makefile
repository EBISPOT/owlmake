# Several files are copied and moved into a directory. Where there is none, the command
# fails before it touches any of them.
all:
	-$(MAKE) -k moved.txt moved-onto-a-file.txt copied.txt copied-onto-a-file.txt ignored.txt or.txt
	$(MAKE) into-a-directory.txt

%.in:
	echo "$*" > $@

moved.txt: a.in b.in
	mv $^ nowhere
	touch $@

moved-onto-a-file.txt: c.in d.in
	echo kept > there.log
	mv $^ there.log
	touch $@

copied.txt: a.in b.in
	cp $^ nowhere
	touch $@

copied-onto-a-file.txt: a.in b.in
	echo kept > here.log
	cp $^ here.log
	touch $@

ignored.txt: e.in f.in
	-mv $^ nowhere
	touch $@

or.txt: a.in b.in
	cp $^ nowhere || echo "not copied" > $@

into-a-directory.txt: g.in h.in
	mkdir -p in out
	cp $^ in
	mv $^ out
	cat in/* out/* > $@

.PRECIOUS: %.in
