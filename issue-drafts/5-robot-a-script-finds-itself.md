# A script that works out for itself where `robot` is can run another robot than owlmake's, with nothing said

Suggested priority: low

## What happens

A recipe runs a script of the repository, and the script starts `tools/robot`:

```sh
#!/bin/sh
tools/robot --version
```

If `tools/robot` is a launcher that runs `java -jar robot.jar`, owlmake's own command runs, as it should. If it is any other program (a shell script that prints something, a compiled one), that program runs, and owlmake says nothing. It is the same where the script puts the path together (`T=tools; $T/robot`), reads it from a file (`$(cat where) --version`), or is given it in two parts by the recipe (`T=tools; ./x.sh "$$T/robot"`).

These run owlmake's command whatever `tools/robot` is: a path the recipe itself names or puts together, one it gives the script whole (`./x.sh tools/robot`, `r=tools/robot; ./x.sh "$$r"`), and one it gives in the environment (`R=tools/robot ./x.sh`).

## What should happen

A program called `robot` is owlmake's however a step reaches it (`CLAUDE.md`), or the run says that another one ran.

## Who is affected

A repository that holds a `robot` that is neither ROBOT's launcher nor owlmake's, and starts it from a script. None is known. EFO, which commits a `bin/robot`, holds ROBOT's launcher.

## Compared with

GNU Make 4.3 with `/bin/sh`, on the branch of issue #891, which fixed the lines of a recipe.
