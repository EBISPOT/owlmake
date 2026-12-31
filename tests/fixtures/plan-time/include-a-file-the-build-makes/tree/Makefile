include made.mk
-include there.mk
sinclude by-a-pattern.mk
out.txt:
	echo "[$(X)]" > $@
made.mk:
	echo "X = made" > $@
there.mk: data.txt
	echo "X = $$(cat $<)" > $@
%.mk: %.in
	cat $< > $@
