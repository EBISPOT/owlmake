An import module that is made from the merged mirror has the mirror of its own name made before the others

What happens

Where a repository makes its import modules from one merged mirror, and a run asks for the module `c`, owlmake makes `mirror/c.owl` first and then the other mirrors in the order the merged one names them. `make` keeps to that order.

    ONT = x
    IMPORTS = b c
    imports/%_import.owl: mirror/merged.owl
    	cp $< $@
    mirror/merged.owl: mirror/b.owl mirror/c.owl
    	cat $^ > $@
    mirror/b.owl: b.ofn
    	cp $< $@
    mirror/c.owl: c.ofn
    	cp $< $@

`make imports/c_import.owl` makes b, c and the merged one; `om make imports/c_import.owl` makes c, b and the merged one.

What should happen

The mirrors are made in the order the rule names them. It shows only where a mirror fails and the run stops there: `make` has then made the mirrors before it, and owlmake others.

Who is affected

A repository whose modules are made from a merged mirror, in a run that names a module and in which a mirror fails. The files of a run that succeeds are the same.

Suggested priority: low

Compared with

GNU Make 4.3. Of 1,320 random builds 2 differ, both for this kind of reason: the run stops at the first failure and another mirror had been made by then.
