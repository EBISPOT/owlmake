`om reduce` deletes a parent that only the deleted line itself supports, where a class is linked to itself

What happens

`om reduce` takes away a subclass line where another way through the hierarchy says the same. An ontology says three things:

- `X_1` is below "has R some `X_1`";
- whatever "has R some `X_2`" is an `X_2`;
- `X_1` is below `X_2`.

`om reduce` deletes the third. Its reason is that "has R some `X_1`" stands between the two: `X_1` is below it, and it is below `X_2`. But it is below `X_2` only because `X_1` is, which is the line that was deleted. In the file that is written nothing says any more that `X_1` is an `X_2`.

What should happen

The line stays. A line is taken away only where the lines that are left still say it.

Who is affected

Ontologies that have both a class related to itself and a rule of the form "whatever is related to an X is an X". In the merged files of CL, EFO, GO, RO and Uberon no such loss was looked for.

Suggested priority: low

Compared with

ROBOT 1.9.11 (image odkfull v1.7), with ELK and with HermiT: it deletes the same line, so owlmake would do this only for a repository that follows an ODK release. #1243 fixed the more common case, a class whose own definition names it; this one is left. Found while fixing #1243.
