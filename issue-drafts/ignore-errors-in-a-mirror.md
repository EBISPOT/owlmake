With `-i`, a mirror whose recipe has a failing line is not finished

What happens

`make -i` goes on past a line of a recipe that fails with the next line. owlmake does that for an ordinary target. For a mirror it stops at the line that failed and leaves the lines after it out, so the mirror is missing, or is still the one an earlier run left.

    ONT = x
    IMPORTS = b
    all: out.txt
    out.txt: mirror/b.owl
    	cp $< $@
    mirror/b.owl: b.ofn
    	false
    	cp $< $@
    imports/%_import.owl: mirror/%.owl
    	cp $< $@

`make -i out.txt` writes `mirror/b.owl` and `out.txt`. `om make -i out.txt` writes neither. Both end with status 0.

What should happen

The lines after the one that failed are run, as they are for any other target.

Who is affected

A repository with a mirror recipe of its own, in a run with `-i`. No workflow is known to use both.

Suggested priority: low

Compared with

GNU Make 4.3, over 490 runs of small builds in which a target fails: 42 differ, all of them with `-i` and all for this reason.
