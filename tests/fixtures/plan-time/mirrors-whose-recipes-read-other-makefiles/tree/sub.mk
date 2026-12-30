part.ofn: own.ofn
	cat $< > $@
	echo sub made $@ >> runs.txt
