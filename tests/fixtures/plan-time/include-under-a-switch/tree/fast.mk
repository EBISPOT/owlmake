X = fast
part.txt: made.txt
	cat $< > $@
made.txt:
	echo made > $@
ifeq ($(LONG),true)
MODE = long
endif
