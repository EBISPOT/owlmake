# One value of X leaves a file no rule, where a switch gives it one of two. What the value
# says of the file is so for either.
MIR = true
ifeq ($(X),kept)
ifeq ($(MIR),false)
t.txt: b.in
	cat $< > $@
endif
else
ifeq ($(MIR),true)
t.txt: a.in
	cat $< > $@
else
t.txt: a.in b.in
	cat $^ > $@
endif
endif
