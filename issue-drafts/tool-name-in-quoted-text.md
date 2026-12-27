# owlmake writes its own path into quoted text that names `robot` after a semicolon

Suggested priority: medium

## What happens

Before owlmake hands a recipe line to a shell, it replaces the names of tools it stands in for, such as `robot`, with its own path. It does this inside quoted text too, where the text has a `;` just ahead of the name. The text that comes out is not what the recipe says. Nothing is reported.

## What should happen

Quoted text is left as it is. Only a command is replaced.

## Who is affected

A recipe that writes or prints a sentence such as "failed; robot found errors" through a pipe, or in any other line that goes to a shell. A plain `echo` to a file or to the screen is not affected, because owlmake writes that itself.

## How to reproduce

```make
a:
	echo "say; robot x" | cat > $@
```

`make a` writes `say; robot x`. `om make a` writes `say; /path/to/om __emulate-robot-version= robot x`.

The replacing is done by `rewrite_tools` in `src/build/recipe.rs`.
