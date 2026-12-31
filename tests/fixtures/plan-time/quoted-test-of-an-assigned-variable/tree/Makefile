MODE = fast
out.txt: $(MODE).txt
	if [ "$(MODE)" = fast ]; then cat $< > $@; else echo slow > $@; fi
	if [ "$(MODE)" != 'fast' ]; then echo slow >> $@; fi
	if [ "$(MODE) way" = "fast way" ] && [ fast = "$(MODE)" ]; then echo way >> $@; fi
