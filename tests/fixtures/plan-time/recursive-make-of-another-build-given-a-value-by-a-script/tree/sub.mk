W = 1
ifeq ($(W),2)
part.txt:
	echo "two: $(W)" > $@
else
part.txt:
	echo "one: $(W)" > $@
endif
