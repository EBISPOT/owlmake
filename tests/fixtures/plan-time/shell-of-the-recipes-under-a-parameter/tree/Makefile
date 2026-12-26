ifeq ($(ODK_DEBUG),yes)
SHELL = scripts/wrap.sh
endif
out.txt: in.txt
	cp $< $@; false; echo more >> $@
