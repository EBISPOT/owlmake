# What `pwd` prints is the directory the build runs in, as `$(CURDIR)` is. A step that names
# a file under it names one of the build's own, and the text of a line has the path itself.
HERE := $(shell pwd)
AGAIN = $(shell pwd)
ONE := $(realpath $(HERE)/.)
UP := $(realpath $(HERE)/../)

out.txt: made.ofn again.ofn
	cat $^ > $@
	cat "$(HERE)/sub/data.txt" $(AGAIN)/sub/data.txt >> $@
	test "$(UP)" = "$$(dirname "$(HERE)")" && echo above >> $@
	test "$(ONE)" = "$(CURDIR)" && echo here >> $@
made.ofn: a.ofn
	robot merge -i $(HERE)/a.ofn -i $(AGAIN)/sub/b.ofn -o $(CURDIR)/$@
again.ofn: made.ofn
	robot remove -i $(ONE)/$< --term-file $(HERE)/sub/terms.txt -o $@
