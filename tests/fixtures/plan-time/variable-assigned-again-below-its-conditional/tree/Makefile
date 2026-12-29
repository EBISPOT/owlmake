# A conditional reads V above the line that gives it another value. No run that names V has both.
V = a

ifeq ($(V),a)
SAID = first
else
SAID = another
endif

V = b

out.txt:
	echo "$(SAID) $(V)" > $@
