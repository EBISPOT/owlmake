# A run may give the release version no text. A shell then has one word less where the version
# is a word by itself, and the text as it stands where it is in quotes.
VERSION = 1
x.txt:
	echo x $(VERSION) > $@
y.txt:
	echo "x $(VERSION)" > $@
z.txt:
	echo x $(VERSION) > $@ && echo $(VERSION) $(VERSION) b >> $@
