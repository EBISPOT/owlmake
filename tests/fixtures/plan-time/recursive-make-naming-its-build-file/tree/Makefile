# A make a recipe starts may name the file it is configured in, in any spelling.
WHO ?= nobody

out.txt: a.txt
	$(MAKE) -f Makefile one.txt
	$(MAKE) -fMakefile two.txt WHO=two
	$(MAKE) --file=Makefile three.txt
	$(MAKE) --file Makefile four.txt
	$(MAKE) --makefile=./Makefile five.txt
	$(MAKE) -kf Makefile six.txt
	cat one.txt two.txt three.txt four.txt five.txt six.txt > $@

one.txt two.txt three.txt four.txt five.txt six.txt: a.txt
	echo "$@ by $(WHO)" > $@
