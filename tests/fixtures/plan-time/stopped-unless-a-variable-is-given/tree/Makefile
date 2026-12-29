# A build that says nothing of WHO stops before anything runs, and so does one that says
# WHO and nothing of WHERE. The makes a recipe starts are given both.
ifndef WHO
$(error WHO is unset: say who runs the build)
endif

ifeq ($(strip $(WHERE)),)
$(error $(WHO) runs the build, and WHERE is unset)
endif

out.txt:
	echo "$(WHO) in $(WHERE)" > $@
	$(MAKE) sub.txt WHO=another
	cat sub.txt >> $@

sub.txt:
	echo "$(WHO) in $(WHERE)" > $@
