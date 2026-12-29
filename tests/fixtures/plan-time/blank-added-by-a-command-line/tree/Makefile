# A command line adds a blank to the value a file is named with. The list is the two words
# it was, and a build that holds the blank anywhere else is refused by the name of the variable.
X = a
Y = b

out.txt: $(X).txt
	echo "[$^] [$(Y)]" > $@

%.txt:
	echo $@ > $@
