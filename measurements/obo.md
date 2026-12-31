# OBO files measured over released ontologies

A build that emulates an ODK release has to write the bytes it always wrote, and one that emulates none a file that
reads back as the ontology it was written from. Both are counted here over 110 ontologies: 105 released `.owl` files of
the OBO Foundry and the edit files of UBERON, CL, MONDO, HPO and GO. The recorded files of ROBOT and OWLTools for small
inputs, one fault each, are in `tests/fixtures/emulation`.

## How to run it

`measurements/obo/harness` holds the list and the scripts. They need Python 3.10 and two builds of `om`, and docker for
the last one.

```sh
H=measurements/obo/harness
$H/obo_corpus.py fetch CORPUS                                   # about 1.1 GB, once
$H/obo_corpus.py run CORPUS NEW --base BASE --out KEPT > t.tsv  # 7 minutes on 4 CPUs
$H/robot_reads.sh KEPT                                          # whether ROBOT 1.9.11 reads the files
$H/obo_corpus.py read-back NEW CORPUS/cl.owl KEPT/cl.owl.obo    # each statement one file loses or makes up
```

`BASE` is a build of `dev`, `NEW` one of the change. Build each with `cargo build --profile fast` and a
`CARGO_TARGET_DIR` of its own: two worktrees that share one get each other's binary, and the counts then compare a
binary with itself. `run` says how many entries the list of each new binary has, for holding it against
`docs/emulation.md` of its commit. A change that is meant to move no byte leaves `same` or `refused by both` in every
`odk-` column.

| Column | What it says |
|---|---|
| `odk-1.5` to `odk-1.7` | Whether `BASE` and `NEW` write the same bytes where a build emulates that release |
| `default` | The size of the file with nothing emulated |
| `new lines`, `gone lines` | How it differs from the one of `BASE`. A line that only stands elsewhere is not counted |
| `lost`, `made up` | Statements that do not come back as they stood, and ones that were not there |
| `undeclared` | Declarations of something that nothing read back names |

Not counted as made up is what reading any OBO file states of its own accord: the id of each frame, the header's
namespace for a term without one, the labels of the format's own properties, and what an `alt_id:` says of the merged
term. `X below (A and B)` comes back as its two parts, and is not counted as lost. An `intersectionOf` or `unionOf` with one
class in its list is that class, as OWL 2 reads it: ECO and OPMI have such lists.

`corpus.tsv` has the size and the sha256 of each file on 30 December 2026. The addresses are those of the latest
release, so `fetch` says which files are another version by now. Hold two binaries against each other over one download.
The edit files have their `import:` lines taken out, as the files they name are not in the corpus.

## The measurement of 31 December 2026

`NEW` is `om` of 99c82c13 (#1265, sha256 `28693b9a5f60…`), `BASE` that of aa345d68 (#1272, `ec367516a681…`), both by
`cargo build --profile fast`.

- Under each of ODK 1.5.4, 1.6, 1.6.1 and 1.7, 105 files have the same bytes and 5 are refused by both.
- With nothing emulated, 109 of 110 are written and 105 of those read back whole. DIDEO is refused, as a file it
  imports is not served.
- CIO, FOBI and SPD lose the annotation of the ontology that says which version of the OBO format it was in.
- Four texts of MICRO come back changed: their language tag is no language (`xml:lang="25 °c"`).
- 93 files differ from those of `BASE`, by 5,370 lines that are new and 5,186 that are gone.

`measurements/obo/results/2026-12-31.tsv` has the row of every file.

## What it does not say

No repository is built, and only `convert` is run: `owltools` and `ontology-release-runner` write OBO by the same code
and were not measured with these scripts. Thirteen more ontologies were asked for and are not in the corpus, each larger
than 80 MB or not served on that day: EXO, FBbt, FLOPO, GNO, GO, MONDO, MP, OBA, PCL, SWO, UBERON, VT and XPO. ROBOT reads
what it is given without its imports.
