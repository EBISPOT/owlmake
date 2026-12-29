# With its blank, the value of A names two files. No plan holds that build and the one of a run
# that names A without it, under both halves of a switch: it holds the first.
A = a # note
MIR = true
ifneq ($(MIR),false)
X = $(A).txt
else
X = b.txt
endif

out.txt: $(X)
	cat $^ > $@

a .txt a.txt b.txt:
	echo made $@ > $@
