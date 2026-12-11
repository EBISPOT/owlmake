out.txt:
	if [ "$(shell cat flag.txt)" = yes ]; then echo some > $@; else echo none > $@; fi

set.txt:
	if [ "$(shell cat note.txt)" ]; then echo some > $@; else echo none > $@; fi
