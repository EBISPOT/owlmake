# The blanks of two variables decide one step. A run that names neither has both.
MIR = true # note
A = a # note
ifneq ($(MIR),false)
X = on
else
X = off
endif

out.txt:
	if [ "$(MIR)" = true ] && [ "$(subst x,y,$(A))" = a ]; then echo "both $(X)" > $@; else echo "neither $(X)" > $@; fi
