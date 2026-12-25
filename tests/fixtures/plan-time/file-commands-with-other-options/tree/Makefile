NONE =

# Options owlmake's own copy, move and mkdir do not take: each command runs as
# it is written.
out.txt: in/a.txt in/deep/b.txt
	cp -t kept $^
	cp -b in/a.txt kept/b.txt
	mv -u kept/a.txt kept/c.txt
	mkdir -m 755 made
	cat kept/b.txt kept/c.txt kept/k.txt > made/all.txt
	rm -f $(NONE)
	mkdir -p new/$(<D) $(@D)/new/$(@F)
	echo "$(@D) $(@F) $(<D) $(<F) $(^D) $(^F)" > $@
