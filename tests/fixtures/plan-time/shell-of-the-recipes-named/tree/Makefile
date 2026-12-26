NAMED = bash
SHELL := $(NAMED)
.SHELLFLAGS := -eu -o pipefail -c

out.txt: in.txt lines.txt branch.txt loop.txt captured.txt
	echo "$@ in $(SHELL), $(NAMED)" > $@
	[[ -s $< ]] && cat lines.txt branch.txt loop.txt captured.txt >> $@

lines.txt: in.txt
	echo start > $@
	grep b $< | sed s/b/x/ >> $@
	-grep nothing $< | cat >> $@ && echo past a pipeline >> $@
	-grep -q nothing $<; echo past a command >> $@
	-echo "$$NO_SUCH_NAME"; echo past a name >> $@
	-false && echo never >> $@; echo past a list >> $@
	-false || echo answered >> $@

branch.txt: in.txt
	-if [ -f $< ]; then grep -q nothing $<; echo past a command of a body >> $@; fi
	if [ -f $< ]; then cat $< >> $@; else echo none >> $@; fi

loop.txt: in.txt
	-for f in a b; do echo $$f >> $@; grep -q nothing $<; done
	for f in a b; do echo $$f >> $@; done; test -s $@

captured.txt: in.txt
	echo "$(shell grep nothing $< | cat; echo $$-)" > $@
	echo "$(shell echo $$-)" >> $@
