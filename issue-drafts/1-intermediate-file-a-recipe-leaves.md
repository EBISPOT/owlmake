# A file named in `.INTERMEDIATE` is kept or removed otherwise than make does, where the run finds it already there

Suggested priority: low

## What happens

The files a build makes are the same. What is left in the folder at the end is not.

```make
.PHONY: y x
.INTERMEDIATE: f.b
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

`f.a` is 200 seconds old. Each row is `make y x`, and `om make y x` from the plan alone.

| There before the run | Makes, on both sides | make leaves | owlmake leaves |
|---|---|---|---|
| `f.a`, `f.c` (100 s old) | `f.b f.c f.d` | `f.a f.b f.c f.d` | `f.a f.c f.d` |
| `f.a`, `f.b` (100 s old) | `f.b f.c f.d` | `f.a f.d` | `f.a f.b f.d` |

GNU Make 4.3 and 4.4.1 agree in both rows.

## What should happen

`f.b` stays in the first case and goes in the second, as make has it.

## Who is affected

A repository that names a file in `.INTERMEDIATE` and has a recipe that puts that file in place in the same run. None is known. Only what is left in the folder differs.

## Compared with

GNU Make 4.3 and 4.4.1, on the branch of issue #878. Of 27 combinations of files and ages for each kind of recipe, 10 differ where the recipe leaves an old `f.b` and 15 where it leaves a new one. With a rule of its own for each file, all 81 combinations are as make has them. Issue #878 is the same matter for files named nowhere, which is fixed.
