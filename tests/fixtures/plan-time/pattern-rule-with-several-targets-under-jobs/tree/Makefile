# One run of the recipe of a pattern rule makes all its targets, however many jobs there are
# to run it for each: `f.two` is made with `f.one` though the recipe does not write it. It
# runs for the first the build comes to.
out.txt: f.g f.h f.k f.one f.two
	cat f.g f.h f.k f.one runs.txt > $@

%.g %.h %.k: %.a
	echo "one run for $*, by $@" >> runs.txt
	sleep 0.2
	echo g > $*.g; echo h > $*.h; echo k > $*.k

%.one %.two: f.g
	echo one > $*.one
	echo "one run for two" >> runs.txt
.PRECIOUS: %.g %.h %.k %.one %.two
