# What stays of the files made on the way to `one.d` and `two.d` is another thing under each
# value of KEEP, and so is whether `mid.txt`, once it is gone, is made again.
KEEP = true
DEEP = true

out.txt: mid.txt
	cat mid.txt log.txt > $@

mid.txt: one.a
	echo mid >> log.txt
	cp $< $@

ifeq ($(KEEP),true)
.SECONDARY: one.g mid.txt
ifeq ($(DEEP),true)
.SECONDARY: one.h
endif
else
.PRECIOUS: %.h
endif

%.d: %.g
	cp $< $@

%.g: %.h
	cp $< $@

%.h: %.a
	cp $< $@
