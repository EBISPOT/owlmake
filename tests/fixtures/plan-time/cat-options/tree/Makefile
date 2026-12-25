# `cat` given an option writes something other than the bytes of its files, and a word
# that starts with `-` names no file.
numbered.txt: in.txt
	cat -n in.txt > $@
numbered-on.txt: in.txt
	echo first > $@
	cat -b in.txt >> $@
ends-shown.txt: in.txt
	cat -E in.txt in.txt > ends.tmp && cat ends.tmp > $@
options-ended.txt: in.txt
	cat -- in.txt > $@
in-a-branch.txt: in.txt
	if [ -f in.txt ]; then cat -s in.txt > $@; fi
