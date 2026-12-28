FAST = false
a.txt:
	echo a > $@
b.txt:
	echo b > $@
c.txt:
	echo c > $@
ifeq ($(FAST),true)
.DEFAULT_GOAL := c.txt
else
.DEFAULT_GOAL := b.txt
endif
