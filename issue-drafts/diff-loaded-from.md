# A `diff` after another command does not say which file the left ontology came from

Suggested priority: low

Found while fixing #894.

## What happens

In the Markdown and HTML reports of a `diff` that follows another command, "Loaded from" is empty for the left ontology:

```
- Loaded from: ``
```

A second small difference is in the plain report. After `template`, an ontology without a name is called `Anonymous-2`, and ROBOT calls it `Anonymous-0`.

## What should happen

ROBOT 1.9.11 names the file that the first command of the line read: ``- Loaded from: `file:/…/a.ofn` ``.

## Who is affected

Few: people who read the Markdown or HTML report of such a line. The differences listed are the same.

## How to reproduce

```
om merge -i a.ofn diff --right b.ofn -f markdown -o o.md
```
