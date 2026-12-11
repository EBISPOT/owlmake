SET = a
out.txt: $(SET).txt
	cp $< $@
	if [ $(SET) = a ]; then echo "first" >> $@; fi
a.txt b.txt:
	echo $@ > $@
