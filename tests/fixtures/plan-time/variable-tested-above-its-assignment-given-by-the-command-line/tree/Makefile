ifeq ($(MODE),fast)
half.txt:
	echo "the fast half" > $@
else
half.txt:
	echo "the other half" > $@
endif
MODE = plain
IMP_ABOVE := $(IMP)
ifeq ($(IMP),true)
imports.txt:
	echo "imports on, above [$(IMP_ABOVE)], below [$(IMP)]" > $@
else
imports.txt:
	echo "imports off, above [$(IMP_ABOVE)], below [$(IMP)]" > $@
endif
IMP = false
below.txt:
	echo "mode $(MODE)" > $@
own.txt: MODE = own
own.txt:
	echo "own mode $(MODE)" > $@
out.txt: half.txt imports.txt below.txt own.txt
	cat half.txt imports.txt below.txt own.txt > $@
