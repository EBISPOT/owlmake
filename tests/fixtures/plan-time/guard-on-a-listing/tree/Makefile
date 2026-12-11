FILES = $(wildcard parts/*.txt)

out.txt:
	if [ "$(FILES)" ]; then echo some > $@; else echo none > $@; fi

none.txt:
	if [ "$(wildcard none/*.txt)" ]; then echo some > $@; else echo none > $@; fi

both.txt:
	if [ "$(wildcard none/*.txt)" ] || [ "$(FILES)" ] && [ true = true ]; then echo some > $@; else echo none > $@; fi
