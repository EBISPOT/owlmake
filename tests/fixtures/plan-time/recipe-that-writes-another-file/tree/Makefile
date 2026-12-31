ROBOT = robot

all: after.txt diff-xy.txt moved.txt v.owl tests.txt

t.txt:
	echo hi > other.txt

after.txt: t.txt
	echo after > $@

diff-%.txt: x.owl y.owl | reports
	$(ROBOT) diff --left x.owl --right y.owl --output reports/$*.txt

moved.txt: | reports
	echo moved > $@
	mv $@ reports/moved.txt

v.owl: x.owl | reports
	cp $< reports/v.owl

tests.txt: v.owl
	$(ROBOT) query --input x.owl --query labels.rq reports/labels.tsv

reports:
	mkdir -p $@
