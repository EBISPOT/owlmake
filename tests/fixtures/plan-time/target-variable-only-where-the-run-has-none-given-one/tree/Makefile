all: one.txt two.txt three.txt four.txt
	cat $^ > out.txt
one.txt: FRESH ?= mild
one.txt:
	echo "$(FRESH)" > $@
two.txt: export TASTE ?= $@ sweet
two.txt:
	echo "$(TASTE) [$$TASTE]" > $@
three.txt: KIND ?= plain
three.txt:
	echo "$(KIND)" > $@
# Nothing gives the others one.
four.txt:
	echo "[$(FRESH)] [$(TASTE)] [$(KIND)]" > $@
