SCRIPTS = scripts

ifeq ($(ODK_DEBUG),yes)
SHELL = $(SCRIPTS)/wrap.sh
endif

out.txt: in.txt
	cp $< $@; false; echo more >> $@
	echo "scripts are in $(SCRIPTS)" >> $@
