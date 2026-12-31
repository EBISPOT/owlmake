# A run may make any of several names one file, and all of them.
X ?= a
Y ?= b
DIR ?= data

out.txt: $(X).txt $(Y).txt c.txt
	cat $^ > $@
	echo "$^" >> $@

here.txt: $(DIR)/c.txt c.txt
	cat $^ > $@
	echo "$^" >> $@

twice.txt:: $(X).txt c.txt
	echo "first $^" > $@
twice.txt:: b.txt $(Y).txt
	echo "second $^" >> $@
