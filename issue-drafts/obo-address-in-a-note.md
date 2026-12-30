An address in a note on a statement comes back from an OBO file as a plain text

## What happens

A statement can carry a note whose value is an address, such as "the source of this parent is the term X_3":

```
SubClassOf(Annotation(oboInOwl:source X_3) X_1 X_2)
```

In an `.obo` file that is `is_a: X:2 {source="X:3"}`. The part in braces has room for a text only, so reading the file gives the note the text `"X:3"` in place of the address. The statement itself is right; only its note is not. The same holds for the reason and the source of a mapping (`mapping_justification`), and for an address in the square brackets behind a definition or a synonym. No message is printed.

This is the most frequent difference left between an ontology and its OBO file after #1240:

- `disease_to_phenotype.owl` of EFO: 74,399 of 77,708 statements have such a note
- `hp_import.owl` of EFO: 3,703 of 25,495
- `cl-base.owl` of CL: 2,112 of 47,710
- `uberon-base.owl` of UBERON: 1,049 of 226,285

## What should happen

One of two, and this needs a choice:

- State each such statement whole in the `owl-axioms:` line as well, as owlmake does for the language of a text. Nothing is lost, and nothing changes for people who read the lines. But for `disease_to_phenotype` that is 74,399 more statements in one line, and the file becomes several times as large.
- Leave it, and say so in the documentation of `om convert`.

I recommend the second. A tool that needs these notes as addresses reads OWL, and the first makes large files larger for everybody.

If the first is chosen, a build that emulates an ODK release keeps the bytes it has now, by an entry in the list of #1220.

## Who is affected

Anyone who reads such a file back and asks for the terms a note points to. People who only read the file see the right term.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. It writes the same line and reads it back in the same way.
