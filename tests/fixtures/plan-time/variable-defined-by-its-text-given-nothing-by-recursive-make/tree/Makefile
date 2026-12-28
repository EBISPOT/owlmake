EMPTY =
MODE = $(EMPTY)
ifdef MODE
part.txt:
	echo "defined [$(MODE)]" > $@
else
part.txt:
	echo "not defined" > $@
endif
out.txt: part.txt
	cat part.txt > $@
	rm part.txt
	$(MAKE) part.txt MODE=
	cat part.txt >> $@
