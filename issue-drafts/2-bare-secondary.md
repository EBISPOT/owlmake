# Under a `.SECONDARY:` line that names no file, an old intermediate file does not have its target made again

Suggested priority: low

## What happens

```make
.SECONDARY:
.PHONY: y x
x: f.d
y:
	cp f.a f.b
	touch -d '1 hour ago' f.b
%.d: %.c
	cp $< $@
%.c: %.b
	cp $< $@
%.b: %.a
	cp $< $@
```

`f.a` is 200 seconds old, `f.d` 100, and `f.c` is not there. Three builds of `y x` in a row make:

| | first | second | third |
|---|---|---|---|
| GNU Make 4.3 | nothing | `f.b f.c f.d` | `f.b f.c f.d` |
| GNU Make 4.4.1 | `f.b f.c f.d` | `f.b f.c f.d` | `f.b f.c f.d` |
| owlmake | nothing | nothing | nothing |

With `f.c` there and new, make 4.3 makes `f.b` and `f.c` from the second build on and owlmake from the first.

## What should happen

What the make of the ODK release the build follows does. The plan states the files a `.SECONDARY` line names, and says nothing that tells a line with no names from one that names every file, so a build cannot tell the two apart.

## Who is affected

A Makefile with a bare `.SECONDARY:` and a recipe that puts an old copy of a file on the way in place. None is known. `f.d` is newer than `f.a` either way, so its contents are not out of date.

## Compared with

GNU Make 4.3 and 4.4.1, on the branch of issue #878. 6 of 27 combinations of files and ages differ where the recipe leaves an old `f.b`, none where it leaves a new one, 2 where it leaves an old `f.c`, and 1 where it leaves nothing.
