# `b$$x.txt` is the file `b$x.txt` above `.SECONDEXPANSION`, and `b.txt` below it.
out.txt: b$$x.txt
	echo '$^' > $@

.SECONDEXPANSION:
other.txt: b$$x.txt
	echo '$^' > $@

b$$x.txt b.txt:
	echo '$@' > '$@'
