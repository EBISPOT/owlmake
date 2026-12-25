export LINES_NOW = $(shell wc -l < list.txt)
out.txt: first.txt
	echo "$$LINES_NOW" > $@
	cat first.txt >> $@
first.txt: list.txt
	echo "$$LINES_NOW" > $@
	echo "more" >> list.txt
	echo "$$LINES_NOW" >> $@
