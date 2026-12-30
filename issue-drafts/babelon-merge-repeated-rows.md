# `om babelon merge` keeps repeated rows, where ODK's `babelon merge` drops them

## What happens

`om babelon merge` writes every row of the tables it is given, so a row that stands twice in them stands twice in the merged table. ODK's `babelon merge` drops all but the first of identical rows.

Merging the 13 translation tables of HPO (`obophenotype/hpo-translations`, `main` on 2026-12-30):

| | lines |
|---|---|
| `babelon merge` | 182,050 |
| `om babelon merge` | 182,280 |

The 230 lines more are the repeats of the French table (`hp-fr.babelon.tsv`). With them dropped the two files are the same byte for byte.

A comment in `src/cmd/babelon_tsv.rs`, at `merge`, says that the rows are kept on purpose, while the head of the same file says that the first of a set of identical rows is kept.

## What should happen

The merged table is the one `babelon merge` writes: identical rows once, the first of them kept.

## Who is affected

A repository that builds with translations (`use_translations`), of which HPO is the one with such rows.

Suggested priority: medium

Compared with babelon 0.3.6, the version in both `obolibrary/odkfull:v1.7` and `obolibrary/odkfull:v1.6.1`. Found while testing `om odk-mapping` (issue #205).
