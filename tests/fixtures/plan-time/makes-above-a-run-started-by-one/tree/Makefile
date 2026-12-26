ifeq ($(MAKELEVEL),0)
out.txt: below.txt
	echo "level $(MAKELEVEL)" > $@
	$(MAKE) deeper.txt
	cat below.txt deeper.txt >> $@
else
out.txt: below.txt
	echo "under $(MAKELEVEL) makes" > $@
	cat below.txt >> $@
endif
MAKELEVEL ?= 9
below.txt:
	echo "below, level $(MAKELEVEL)" > $@
deeper.txt:
	if [ $(MAKELEVEL) = 1 ]; then echo "one deeper" > $@; else echo "elsewhere" > $@; fi
