# A conditional reads X, so a run that gives it no value stops before anything is built.
X ?= $(error set X)

ifeq ($(X),a)
SAID = first
else
SAID = another
endif

out.txt:
	echo "$(X) $(SAID)" > $@
