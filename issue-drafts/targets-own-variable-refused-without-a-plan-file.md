# `X=run` is refused for a target with its own `X`, unless a plan file is written first

Suggested priority: low

## What happens

A Makefile gives one target its own value for a variable: `out.txt: X = own`. The run names the variable:
`om make X=run out.txt`.

- With no `owlmake.yaml` in the folder, the run is refused: "`X=run` names nothing this build takes from this
  run".
- With `--regenerate`, or from an `owlmake.yaml` written before, the same run builds, and writes what make writes.

## What should happen

Both build. The plan already holds what is needed: it says how `out.txt` is made when the command line gives `X`.

## Who is affected

Someone who tries owlmake on a repository before writing a plan file. The build stops with an error, so nothing
wrong is written. #465, which is closed, was about a neighbouring case: an exported variable.

## How to reproduce

In a folder with only this Makefile:

    out.txt: X = own
    X = all
    out.txt:
    	echo "[$(X)]" > $@

`make X=run out.txt` (GNU Make 4.3) writes `[run]`. `om make X=run out.txt` is refused and exits 2.
`om make --regenerate X=run out.txt` writes `[run]`.
