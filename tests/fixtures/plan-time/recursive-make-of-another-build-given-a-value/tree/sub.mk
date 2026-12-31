X = a

ifeq ($(X),b)
part.txt:
	echo is-b > $@
else
part.txt plain.txt:
	echo is-$(X) > $@
endif

# What a make is given goes to those its recipes start.
chain.txt:
	$(MAKE) -C deep chain.txt
	$(MAKE) back.txt V=2
