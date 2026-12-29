# FILES is a list of the configuration's under PAT and is never assigned otherwise. The
# environment gives it a value where it is not, and a command line a value the plan has not.
PAT = true
ifeq ($(PAT),true)
FILES = a.txt
endif

out.txt: $(FILES)
	echo "[$^]" > $@

a.txt b.txt:
	echo $@ > $@
