RES ?= data

all: a.out b.log out.txt

# In a run whose folder is the one it builds in, the first and the last are one rule, the last.
%.out: $(RES)/%.txt
	echo from the folder $< > $@

%.out: b.txt
	echo from b $< > $@

%.out: %.txt
	echo from here $< > $@

# The first makes two files, and stands beside the last.
%.log %.sum: $(RES)/%.txt
	echo from the folder $< > $*.log
	echo from the folder $< > $*.sum

%.log: %.txt
	echo from here $< > $@

out.txt: $(RES)/a.txt $(RES)/b.txt
	echo $< $^ $(dir $<) $(RES)/a.txt > $@
	wc -c $< >> $@
	cat $^ >> $@
