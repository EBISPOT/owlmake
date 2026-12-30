two.txt:
	echo two > $@
	$(MAKE) -f one/x.mk -f two/x.mk three.txt

ifeq ($(words $(MAKEFILE_LIST)),2)
three.txt: one.txt
	cat one.txt >> two.txt
endif
