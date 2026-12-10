out.txt: first.txt $(wildcard parts/*.txt)
	cat $^ > $@

first.txt:
	echo z > parts/z.txt
	echo first > $@
