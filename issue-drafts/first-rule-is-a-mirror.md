`om make` without a target does nothing where the first rule of the Makefile makes a mirror

What happens

`make` without a target builds the first target of the Makefile. Where that is the mirror of an import, `om make` without a target builds nothing and ends with status 0. `om make mirror/b.owl` makes it.

    ONT = x
    IMPORTS = b
    mirror/b.owl: b.ofn
    	cp $< $@
    imports/%_import.owl: mirror/%.owl
    	cp $< $@

What should happen

The mirror is made, as `make` makes it. A run that builds nothing should not look like one that built what was asked.

Who is affected

A repository with a Makefile all its own whose first rule is a mirror. The Makefiles the ODK generates start with another rule, so none of those.

Suggested priority: low

Compared with

GNU Make 4.3 on the Makefile above: make writes `mirror/b.owl`; owlmake writes nothing, status 0 for both.
