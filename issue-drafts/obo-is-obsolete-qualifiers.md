Writing OBO: the notes on an `is_obsolete:` line come in another order than ROBOT writes them

## What happens

A term is obsolete, and the statement that makes it so has notes of its own, for example the reason and what replaced it. In an OBO file those notes stand in braces at the end of the line: `is_obsolete: true {…, …}`. owlmake writes them in alphabetical order. ROBOT writes them in an order of its own, which is the same on every run. On the lines of the ten other tags that were tried, owlmake has ROBOT's order already.

Nothing is lost: the notes are the same, and only their order on the line differs.

## What should happen

The notes on `is_obsolete:` have the order ROBOT gives them, by the rule owlmake already uses for the other tags. In `src/io/obo.rs`, the line is written with `quals_with_xrefs`, and the other tags use `quals_with_xrefs_hashset`.

## Who is affected

OHD (`ohd-ontology`): three lines in each of `ohd-base.obo`, `ohd-full.obo` and `ohd-non-classified.obo`. Each release has three files that differ from what the ODK writes. No build stops.

Suggested priority: low

## Compared with

ROBOT 1.9.6 in the image `obolibrary/odkfull:v1.5.2`, on 31 December, with owlmake at `95d3739c`.

- `ohd-base.obo` and `ohd-full.obo` were written nine times each by ROBOT from one input. All nine runs gave the same bytes, and never owlmake's.
- A small file with 11 tags, each with 2, 3, 5 and 7 notes, was written three times by ROBOT. All three gave the same bytes. owlmake's file differs in the `is_obsolete:` lines alone, for each of the four numbers of notes.
