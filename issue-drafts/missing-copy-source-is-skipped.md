# A `cp` or `mv` onto the target whose source is not there is skipped, and the target gets another ontology

Suggested priority: medium

Found while fixing #933.

## What happens

A recipe runs an ontology command and then copies or moves a file onto the target. Where the file it names does not exist, a misspelt name for one, owlmake skips the `cp`, writes the ontology of the command before it to the target and succeeds.

## What should happen

The `cp` fails and so does the target, as in GNU Make.

## Who is affected

Anyone with a wrong file name in such a line: the build is green and the file holds something else. Four of four such recipes differ, `cp` and `mv`, on the same line as the ontology command and on the next.

## How to reproduce

```
o.ofn: a.ofn
	robot merge -i a.ofn -o side.ofn
	cp sied.ofn o.ofn
```

`om make o.ofn` with any ontology as `a.ofn`. GNU Make 4.4.1 stops with an error and there is no `o.ofn`. owlmake writes one.

`left_to_closing_write` in `src/build/mod.rs` takes a copy with no source for the end of `-o $@.tmp && mv $@.tmp $@`, whose steps the planner has already folded into one.
