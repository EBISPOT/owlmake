# Two rules may make `q.t`, and the first needs a file that is not there, so the second makes
# it. What the second one writes is another thing under the other value of the switch, and the
# plan has one place for the rule: it says there how each value makes the name.
IMP = true
ifeq ($(IMP),true)
V = data
else
V = more
endif

all: q.t h.t own.t any-part

%.t: %.no
	echo "no $*" > $@

%.t:
	echo "$* $(V)" > $@

# A target with a rule of its own beside them.
own.t: h.in

# A name that a rule for every name of its start fits as well.
any-%:
	echo "any $* $(V)" > $@
