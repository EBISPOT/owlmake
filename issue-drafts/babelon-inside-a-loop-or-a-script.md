A script or a loop that runs `babelon` fails with "babelon: command not found"

## What happens

`om make` runs `babelon merge`, `babelon convert` and `babelon prepare-translation` itself where one of them is a whole line of a recipe. Where the shell runs it, inside a `for` loop, or from a script the recipe starts, there is no command of that name:

    loop.tsv:
    	for f in a b; do babelon merge data/$$f.tsv data/b.tsv -o loop-$$f.tsv; done; cp loop-a.tsv $@

    /bin/bash: line 1: babelon: command not found

`sh run.sh`, where `run.sh` has the line `babelon merge data/a.tsv data/b.tsv -o script.tsv`, fails the same way. `robot`, `owltools`, `sssom` and the other commands a recipe may start are found in both places.

## What should happen

A loop or a script that starts `babelon` gets owlmake's own command, as one that starts `robot` does.

## Who is affected

Nobody known today. The recipes ODK writes for translations, and those of HPO, give each command a line of its own.

Suggested priority: low

Compared with `obolibrary/odkfull:v1.7`, where `babelon` (0.3.6) is a program that any shell finds. Tried with a build of three targets: the plain line works, the loop and the script fail.
