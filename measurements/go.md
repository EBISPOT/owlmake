# The Gene Ontology, built by `om make` beside make

**Begun, not finished.** Four of the twelve lines of its workflows have been built on both sides.

`geneontology/go-ontology` at `9d4a3804399d78c3f32e35e1753158f2453f2089`. `src/ontology/Makefile` is written by hand (1,080
lines) and there is no ODK yaml. Its plan file has 1,054 lines and is written in 1.8 s.

## What was run, and where

- **make**: GNU Make in `obolibrary/odkfull:v1.6.1`, the image that GO's `run.sh` names (`images/odk`). Twice, `odk` and
  `odk2`, so that what differs by chance is seen.
- **owlmake**: `om make` from the plan alone in Ubuntu 24.04 with Perl, Souffle, Scala CLI and a Java for it, and no ROBOT
  and no ODK (`images/om`). `src/ontology/Makefile`, `run.sh`, `subsets/Makefile` and `src/design_patterns/Makefile` are taken
  out first (`harness/base.sh TAG`).
- Both sides download through one proxy that keeps the first answer to each address (`harness/proxy`), so both are given
  the same bytes. Its certificate is made by mitmproxy when it first runs, and each image needs it as `keep-ca.crt`.
- 4 cores, 15 GB of memory and 8 GB of swap.

`harness/job.sh SIDE CASE` runs the lines of `harness/jobs/CASE.lines` on one side (`odk`, `odk2`, `om.TAG` for the binary
`bin/om-TAG`), and `harness/compare.py CASE TAG` compares every file they wrote. The paths in the scripts are those of the
machine they were written on: `/home/user/go` holds `bin`, `tools` (the harness), `base/co` (a clean checkout) and `runs`.

## Lines

| Line | make | owlmake | Files |
|---|---|---|---|
| `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx14G' travis_test` (every pull request) | 0, 378 s and 383 s, 7.2 GB | 0, 152 s, 4.0 GB | 22 of 23 the same bytes; `reports/referenced_chebi_terms.tsv` has the same rows in another order, and make's two runs differ in it too |
| `touch src/taxon_constraints/present_in_taxon.tsv; make ../taxon_constraints/present_in_taxon_annotations.ofn` | 0, 7 s | 0, under 1 s | 3 of 3 the same bytes |
| `make ../resources/Pathways2GoTerms_human.txt`, then `make imports/reactome_xrefs_import.owl` | 0, 11 s | 0, 1 s | 4 of 4 the same bytes |
| `make extensions/gorel.owl extensions/gorel.obo` | 0, 19 s | **2** | stops at `extensions/gorel.owl` |

The first line was built by the binary of 5a40c10f and the others by that of 7308ca35 (`results/`).

**`gorel.owl` is owlmake's to fix.** `owltools … --merge-imports-closure` refuses an import that has no ontology IRI, and
the module `extensions/gorel-ro-import.owl` has none (`owltools --extract-module -c` writes it so on both sides). OWLTools
merges it and names it `Anonymous-3` in the comment it adds. `later/owltools-unnamed-import.patch` does that. It has not been
compiled or run, and needs a recorded test.

Not built yet:

- `make pattern-docs` (`jobs/patterns.lines`): make's side was started and had not ended.
- `make go-obo-status.md go-owl-diff.md go-plus-owl-diff.md go-obo-txt-diff.md` (`jobs/status.lines`).
- `make RELEASEDATE=… github-release` (`jobs/release.lines`), the release. It is the largest, and needs more than the 8 GB of
  disk that were free here.
- The documented steps in `jobs/docs.txt`: `make test`, `make all_imports`, `make prepare_release`, `make`.

Cannot be built from this machine, whose network refuses `ftp.expasy.org`: `../resources/rhea.rdf.gz`,
`../resources/rhea-relationships.tsv`, `../resources/obsolete_ec.txt` and `../biochebi/chebi_pH7_3_mapping.tsv`.

## As dry runs

All twelve lines print the same commands in the same order as `make -n` does, 247 of them (`jobs/dry.sh`, `drycmp.py`), from
the plan alone, on the binary of 8affd9cf.

## Small Makefiles

`harness/small/tryit.sh CASE…` builds a small Makefile by make and from its plan alone and says what differs, `fx.sh OM
FIXTURE…` builds a fixture of `tests/fixtures/plan-time` with a binary, and `plan14.sh OM OUT` writes the plans of the
fourteen repositories.
