# The environment gives `V` the text that is its default in the other half. In this one a line
# adds to what the environment gives, and nothing gives it a default.
X ?= z
ifeq ($(X),a)
V += 1
else
V ?= 2
endif

out.txt: $(addsuffix .in,$(V))
	cat $^ > $@

%.in:
	echo $@ > $@
