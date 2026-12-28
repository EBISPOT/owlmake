# The shell is to find no such variable, whatever the environment of the run holds.
V = one
undefine V
out.txt:
	echo "$${V-none}" > $@
