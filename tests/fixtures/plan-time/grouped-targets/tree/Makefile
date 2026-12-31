all: out.txt

a.txt b.txt &: v.txt
	echo ran >> runs.txt
	head -1 v.txt > a.txt
	cp a.txt b.txt

out.txt: b.txt a.txt
	cat a.txt b.txt runs.txt > $@
