FAST = false
NAME = plain
out.txt:
	echo "first $(NAME)" > $@
ifeq (a,b)
other.txt:
	echo no >> $@
define BLOCK
odd:
	echo odd
endef
endif
	echo "second $(NAME)" >> $@
ifeq ($(FAST),true)
	echo fast >> $@
else
NAMED = $(NAME)
endif

last.txt:
	echo "$(NAMED)" > $@
