Reading OBO drops lines about relations and descriptions of references, as ROBOT does

## What happens

This lists 5 faults of reading an `.obo` file. ROBOT has every one, and owlmake copies them in every run. No message is printed for any of them.

1. **The description of a reference is dropped.** In `def: "text" [A:1 "described"]` and in `synonym: "s" EXACT [A:1 "d"]` the reference `A:1` is kept and the text beside it is not. On an `xref:` line of its own it is kept.
2. **The definition of a relation is dropped.** In a `[Typedef]`, `intersection_of: R:2` with `intersection_of: R:3` gives nothing, and neither do two `union_of:` lines.
3. **A `relationship:` line of a relation is dropped.** `relationship: R:2 R:3` in a `[Typedef]`.
4. **The parent of a metadata relation is dropped.** `is_a: P:2` in a `[Typedef]` that has `is_metadata_tag: true`.
5. **A date that does not exist is turned into another.** `date: 32:13:2020 10:11` is read as 1 February 2021.

## What should happen

1. The description becomes an annotation of the reference, or is named in a message if there is no place for it.
2. to 4. What OWL can say is read: the parent of a metadata relation is a statement OWL has. For the rest, a message names the line that is left out.
5. The date is refused, or kept as the text it is, with a message.

The rule is that of #1220: by default owlmake gives the correct result, and it writes what the tool writes only for a file that emulates a release whose tool has the fault. Each of these then goes into the one list of #1220.

## Who is affected

People who keep their edit file in OBO and write such lines by hand. Descriptions inside reference lists are the likeliest to be met in real files. I did not count how many ontologies have any of these.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. All 5 were run in owlmake and in ROBOT, and gave the same.
