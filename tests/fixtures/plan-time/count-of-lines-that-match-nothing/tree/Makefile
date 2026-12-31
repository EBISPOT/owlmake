all: none.txt two.txt read.txt some.txt

none.txt: in.txt
	grep -c missing $< > $@ || echo "status $$?" >> $@

two.txt: in.txt other.txt
	grep -c other $^ > $@

read.txt: in.txt
	-cat $< | grep -c missing > $@

some.txt: in.txt
	n=$$(grep -vc missing $<); echo "n=$$n" > $@
