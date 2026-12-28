X = true
Y = false
all: q.t
%.t: %.in
	echo "in $*" > $@
ifeq ($(Y),true)
ifeq ($(X),true)
%.t: %.no
	echo "no $*" > $@
endif
endif
