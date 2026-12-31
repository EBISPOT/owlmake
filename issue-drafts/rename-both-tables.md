`om rename` with a list of terms and a list of address starts also renames terms nobody listed

What happens

`om rename` takes two kinds of list. `--mappings` names single terms: rename this term to that one. `--prefix-mappings` names the start of an address: every term whose address begins with this gets another beginning.

When a command is given both, the single terms are read as address starts too. An ontology has `X_1` and `X_10`. The first list says that `X_1` becomes `Y_1`; the second list is about something else. The result has `Y_1`, and it also has `Y_10`: `X_10` begins with `X_1`, so it was renamed though no list names it. With the first list alone `X_10` stays.

What should happen

A term listed under `--mappings` is renamed, and no other term is, whatever other list the command has.

Who is affected

Anyone who renames single terms and address starts in one command, where the address of one listed term is the beginning of another. Identifiers with a fixed number of digits are safe; ones such as `X_1` and `X_10` are not. No repository looked at for this work gives both lists.

Suggested priority: medium

Compared with

ROBOT 1.9.11 (image odkfull v1.7), on an ontology of three classes: it renames `X_10` as well, so owlmake would do this only for a repository that follows an ODK release. Found while fixing #1243.
