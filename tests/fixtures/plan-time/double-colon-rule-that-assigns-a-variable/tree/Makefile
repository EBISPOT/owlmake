# Each of a target's `::` rules is run where the target is out of date by it, and what the recipe
# of one assigns is there for the recipes run after it, the target's other rules among them.
O = conf
x:: a
	$(eval V := 1)echo one >> $@
x:: b
	echo "V=$(V)" >> $@
p:: a
	$(eval W := $(notdir $<))echo p $(W) >> $@
p:: b
	echo "W=$(W)" >> $@
	$(eval W := second)
p:: c
	echo "W=$(W)" >> $@
q: c
	echo "V=$(V) W=$(W)" > $@
z:: a
	$(eval override O := own)echo z >> $@
z:: b
	echo "O=$(O)" >> $@
