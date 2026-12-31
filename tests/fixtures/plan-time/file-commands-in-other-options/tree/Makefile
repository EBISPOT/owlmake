out.txt: in.txt
	cat $<
	cd sub
	! grep -q absent $<
	mkdir -m 755 made
	cp -rf in.txt sub made
	cp -f in.txt gone.txt
	rm -v gone.txt
	echo made > $@
