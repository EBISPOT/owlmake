# `om make --version` is refused, and `om make -v` starts a build

## What happens

`make --version` and `make -v` print the version of make and exit 0. Nothing is built. A workflow may have such a line to record which tools it ran with.

- `om make --version` exits 2: `error: unexpected argument '--version' found`, with `--verbose` as the suggestion.
- `om make -v` builds the default targets. In owlmake `-v` asks for more messages.

## What should happen

`om make --version` prints owlmake's version and exits 0, as `om --version` does.

`-v` is for the owner to decide. It has a meaning of owlmake's own on every command, and make gives it another. A workflow line `make -v` that becomes `om make -v` then builds the repository where make only prints two lines.

## Who is affected

A workflow with a line `make --version` or `make -v`. None is known. The first stops the workflow with a message. The second costs a build that nobody asked for.

## How to reproduce

In any folder with a Makefile:

```
make --version; echo $?
om make --version; echo $?
make -v
om make -v
```

## Compared with

GNU Make 4.3, and owlmake as it is on dev (dcf6d6d).

Suggested priority: low.
