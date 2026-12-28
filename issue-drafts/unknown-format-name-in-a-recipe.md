# In a recipe, `convert` with a format name that does not exist writes the file anyway

Suggested priority: low

Found while fixing #933.

## What happens

`robot convert -i a.ofn -f nosuch -o o.ofn` in a recipe writes `o.ofn` in the format of its name, and the target succeeds. By hand the same line fails with "unknown format: nosuch".

## What should happen

The target fails, as with ROBOT 1.9.11, and no file is written.

## Who is affected

Someone who misspells a format name in a recipe. It goes unnoticed, and the file may be in another format than was meant. Both recipes tried differ: one that writes the target, and one that writes a file beside it.

## How to reproduce

```
o.ofn: a.ofn
	robot convert -i a.ofn -f nosuch -o o.ofn
```

`om make o.ofn` with any ontology as `a.ofn`.

In `src/build/mod.rs`, `steps_format`, `write_step_output` and the write part way through a recipe read the name with `Format::from_name(f).ok()`, which takes an unknown name for none.
