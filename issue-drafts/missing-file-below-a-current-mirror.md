A mirror that is up to date is made again where a file on the way to it is missing

What happens

A mirror is made from a file that is itself made on the way from another one, both by pattern rules. Where the mirror is there and newer than the first file, and the file between them is not there, `make` leaves all as it is. owlmake makes the file between them and then the mirror again.

    ONT = x
    IMPORTS = b
    all: out.txt
    out.txt: mirror/b.owl
    	cp $< $@
    mirror/%.owl: %.mid
    	cp $< $@
    %.mid: %.txt
    	cp $< $@
    imports/%_import.owl: mirror/%.owl
    	cp $< $@

With `b.txt` older than `mirror/b.owl` and no `b.mid`, `make out.txt` runs only the copy to `out.txt`; `om make out.txt` runs the other two recipes as well.

What should happen

The mirror is left alone, as an ordinary target is in the same place. The files that result are the same, unless a recipe downloads something: then the mirror may change in a run that should not have touched it.

Who is affected

A repository that makes mirrors by a pattern rule from a file made on the way. None is known.

Suggested priority: low

Compared with

GNU Make 4.3 on the Makefile above. This is not the case left open in issue 1186, which is about a file that is there and is reached through a missing one.
