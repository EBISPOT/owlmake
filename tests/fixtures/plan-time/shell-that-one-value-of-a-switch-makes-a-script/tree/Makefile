# One value of a switch, and a run that names one, have the recipes run in a script of the
# repository's. A plan states each recipe one way, by steps owlmake carries out itself here, so
# neither run can be given what the script makes of them.
TIMED = no
ifeq ($(TIMED),yes)
SHELL = ./stamp.sh
endif

out.txt: a.txt
	cp $< $@
	echo again >> $@
