# Each target of a pattern reads one file and writes it again, and the file is not there when
# the plan is written.
names = a b c d e f g h i

out.txt: $(addprefix fix_,$(names))
	cat eqs.txt > $@

copy_%.txt: eqs.txt
	cat eqs.txt > $@

fix_%: copy_%.txt
	cat $< > eqs.new && echo $* >> eqs.new && mv eqs.new eqs.txt
