# A Makefile that make refuses for a colon in a prerequisite is built by owlmake

Suggested priority: low

Found while fixing #921.

## What happens

Where a variable in a prerequisite list holds a name with a colon and no backslash before it (`N = a:b`, `x: $(N)`),
GNU Make stops with `target pattern contains no '%'`. owlmake takes `a:b` for the name of a file and builds `x`.

## What should happen

owlmake refuses the Makefile and names the line, as make does.

## Who is affected

Nobody whose Makefile works with make. Somebody who writes such a line sees the mistake later, when make is used.

## How to reproduce

    N = a:b
    x: $(N)
    	cp $< $@

With a file called `a:b`, `make x` stops (GNU Make 4.3 and 4.4.1). `om make x` writes `x`.
