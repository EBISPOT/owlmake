needs.of/out = in.txt

out.txt: $(needs.of/out)
	echo "$(a/b) $(a.b) $(c-d) $(e+f) $(SPEED)" > $@
	cat $^ >> $@
	$(MAKE) below.txt e+f=5
	cat below.txt >> $@

a/b = 1
c-d ?= none

ifeq ($(speed@home),fast)
SPEED = fast
else
SPEED = slow
endif

in.txt other.txt:
	echo $@ > $@

below.txt:
	echo "$(a/b) $(a.b) $(c-d) $(e+f) $(SPEED)" > $@
