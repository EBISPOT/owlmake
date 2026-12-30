part-b.ofn: other.ofn
	cat $< > $@
	echo other made $@ >> runs.txt
