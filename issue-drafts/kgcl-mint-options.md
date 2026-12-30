# `om kgcl:mint` does not have seven options of ROBOT's `kgcl:mint`

## What happens

The `kgcl:mint` command of ODK's ROBOT plugin has these options, and `om kgcl:mint` refuses each of them by name:

- `--minted-id-prefix`, `--min-id`, `--max-id` and `--pad-width`, which give the new identifiers without a file of ID ranges
- `--id-range-file`, which `om` spells `--id-ranges`
- `--minted-from-property`, which links a new identifier to the temporary one
- `--keep-deprecated`, which leaves the temporary term in the ontology as a deprecated one

`--temp-id-prefix` and `--id-range-name` work.

## What should happen

`om kgcl:mint` takes the options the plugin has, by the names the plugin gives them.

## Who is affected

Nobody known today. The builds on GitHub that run the command (Uberon, the Cell Ontology, EFO) give only the two options that work.

Suggested priority: low

Compared with `robot kgcl:mint --help` in `obolibrary/odkfull:v1.7` (ROBOT 1.9.11). Found while testing `om odk-mapping` (issue #205).
