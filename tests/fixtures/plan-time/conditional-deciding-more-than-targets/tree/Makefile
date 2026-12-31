ifdef QUIET
.PRECIOUS: note.mid
endif
out.txt: note.end
	echo built > $@
%.end: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
