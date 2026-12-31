MODE ?= fast
ifeq ($(MODE),slow)
EXTRA = more
else
EXTRA = less
endif
QUICK = false
out.txt:
	echo "$(EXTRA)" > $@
	if [ $(QUICK) = false ]; then echo "thorough" >> $@; fi
