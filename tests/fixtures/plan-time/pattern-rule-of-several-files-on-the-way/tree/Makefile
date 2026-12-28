all: x y v
.SECONDARY: f.s
x: f.c
	cp $< $@
y: k.d
	cp $< $@
v: f.j
	cp $< $@
%.c: %.g %.h
	cat $^ > $@
%.d: %.i %.g %.h
	cat $^ > $@
%.g %.h %.i: %.a
	echo g of $* > $*.g
	echo h of $* > $*.h
	echo i of $* > $*.i
%.j: %.s %.u
	cat $^ > $@
%.s %.u: %.a
	echo s > $*.s
	echo u > $*.u
%.e: %.i
	cp $< $@
