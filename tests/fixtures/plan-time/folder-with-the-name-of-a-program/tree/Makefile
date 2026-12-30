# A shell variable holds the name of a folder that is called as a program of owlmake's is, and
# that the line makes.
out.txt:
	r=d/robot; mkdir -p $$r; echo hi > $$r/x.txt; cat $$r/x.txt > $@
	p=e/owltools; [ -d $$p ] || mkdir -p "$$p" && touch $$p/y.txt; ls $${p} >> $@
	for d in f/robot g/robot; do mkdir -p $$d && echo $$d >> $@; done
	F=h/robot; mkdir -p h; echo "a file" > $$F; cat < $$F >> $@
	n=i/robot; echo "not there: $$n" >> $@
