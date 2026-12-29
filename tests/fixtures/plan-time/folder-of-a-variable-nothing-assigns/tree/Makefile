# The configuration gives the variable no value, so the path is from the root unless a run
# names a folder. The conditional tells a run that names one from a run that names none.
ifdef HERE
FROM = $(HERE)
else
FROM = nowhere
endif

out.txt: $(HERE)/a.txt
	cat $< > $@
	echo "from $(FROM)" >> $@
