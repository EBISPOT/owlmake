# EFO measured against make

**A person who switched EFO to owlmake today would get the same files from EFO's three
GitHub workflows, from `make all` and from the release, as far as ROBOT repeats its own
output, and in less than half the time.** That holds for `make hermit_check` too, a check that
editors run by hand: it failed with owlmake in the runs below and passes since #1262. EFO
must keep its `get_mirrors.sh`, which no make target ever ran, Java for its own bubastis
jar, and Python for its own scripts.

EBISPOT/efo was built by `make` in ODK and by `om make` from `owlmake.yaml` alone,
with every output file compared byte for byte. The first part covers the 109 targets
owlmake lists, as of 30 December 2026. The two parts after it are the first run of
that day, on an earlier commit, and the full measurement of 25 December.

# 30 December 2026, second run (dev 6d541234)

## Result

| of the 109 targets | |
|---|---:|
| files that are identical | 72 |
| targets that name an action and end alike, with files that are identical or counted in this table | 22 |
| different only as ROBOT, or a clock, differs from one run to the next | 7 |
| cannot be built on either side, for the same reason | 6 |
| **owlmake's fault: `hermit_check` and its file `build/efo-hermit.owl`** | **2** |

106 of the 109 were run on both sides: 97 on dev `6d541234`, and 9 on `5caa938a`, earlier
the same day. The other 3 need a file that is gone from the web. The table at the end
says it for each.

## What was measured

| | |
|---|---|
| owlmake | dev `6d541234dbacad42725c5a589bd910aaa93fc17b`, built with `cargo build --profile fast` from a clean checkout of `38b2ee7e`, which adds only this file to it. om 0.5.0, sha256 `c43c6e92a45cbf60…` |
| EFO | `00dd3dc2d2e73fccb205f42ed70319fb950cd2ca`, still the head of master |
| ODK | `obolibrary/odkfull:v1.5.1` (`sha256:1c5394d0b19d…`), GNU Make 4.3. EFO's Makefile runs its own ROBOT 1.9.7; `feature_diff` runs the image's, 1.9.6 |
| mirrors | the 16 files `get_mirrors.sh` names, downloaded once on 30 December and the same for both sides. ChEBI has 896 MB and PR 1.28 GB |

The binary was seen to do what `6d541234` added: with `export WHO ?= $@` in a Makefile,
a recipe has `WHO`.

The method is that of the parts below. On the om side the Makefile and the other build
files, 24 in all, were out of the tree. Its only Java processes were the three runs of
EFO's bubastis jar. The jobs ran beside each other, so their times say little, but for
`make all` below.

## The jobs

Each job has a tree of its own on each side. C and D start from the tree job H left.

| job | lines, in order |
|---|---|
| A | `imports/mondo_import.owl`; `remove-defs-no-genus` |
| B | `hermit_check` |
| C | `all_components`; `all_gwas`; `trait_reports`; `build/efo-edit-functional.owl`; `components/efo_terms.txt components/efo_foreign_preserve_terms.txt`; `qc/diff_efo-uberon.txt`; `edit_diff`; `build/fbbt-self-xref.txt` |
| D | `feature_diff`; `feature_diff_md` (with a `tmp` folder there, which they need) |
| E | with the mirrors: `all`; then `reports/report-uniprot-efo-map.tsv -B`; `components/gwas_template.owl` |
| F | with the mirrors: `imports/mondo_import.owl`; `imports/obi_import.owl -B`; `components/d2p_mondo-owl.ttl`; `components/disease_to_phenotype.owl`; `foreign_axioms`; `foreign_axiom_diff`; `qc/uberon_diff.txt`; `nuclear_strike` |
| G | `mirror/mondo.owl`; `build/efo.owl RELEASE_REASONER=HermiT`; `release_notes PREVIOUS_VERSION=3.95.0`; `release_notes PREVIOUS_VERSION=3.96.0`, both without a `RELEASE_DATE` |
| H | in a clean checkout: `all`; then `make` alone |

Files written by both sides. The mirrors that were laid in the trees are not counted.
*Carried* are committed files that neither side wrote, which is no agreement.

| job | written by both | identical | different | carried |
|---|---:|---:|---:|---:|
| A | 5 | 4 | 1 | 259 |
| B | 10 | 7 | 3 | 260 |
| C | 16 | 14 | 2 | not counted |
| D | 8 | 8 | 0 | not counted |
| E, `all` | 54 | 51 | 3 | 221 |
| E, the two lines after it | 2 | 2 | 0 | |
| F | 24 | 22 | 2 | 250 |
| G | 12 | 11 | 1 | not counted |
| H | 4 | 4 | 0 | 260 |

Every line ended with the same status on both sides, but for `hermit_check`.
The only file om alone wrote is the plan, `owlmake.yaml` (47,284 bytes).

## `make all`

- **In a clean checkout** both sides build the MONDO import, then stop with the same
  message: no rule makes `mirror/hancestro.owl`. EFO needs `get_mirrors.sh` to be run
  first. `make` alone does the same.
- **With fresh mirrors** both run to the end. All 14 import modules, their 14 term lists,
  the components, the release and the QC reports are identical, except `efo.obo` (and its
  copy) and `build/label-synonym-data.tsv`. `sparql_test` passes its 11 checks on both
  sides. Three modules differ from the committed ones, since ChEBI, FBbi and OBA have
  moved on: the same on both sides.
- owlmake took 9:50 and at most 7.0 GB, with one make build running beside it. Make took
  23:52 and 9.8 GB, alone on the machine (`ROBOT_JAVA_ARGS=-Xmx10G`). Downloading the
  mirrors is in neither.

## `hermit_check`

**Since #1262 it passes with owlmake as well**, with all six files of `build/` identical to
make's: "D7" in the third part has that run. What follows is what this run found, before it.

It passes with make and fails with owlmake, as on 25 December. ROBOT 1.9.7's HermiT misses
15 subclass relations that EFO entails, and EFO takes the same 15 out of its ELK release
so that both agree. owlmake finds them, also in a build that emulates ROBOT 1.9.7.
Their rows are exactly those of `src/templates/elk_pruned.csv`.

| file in `src/ontology/build` | make | om |
|---|---:|---:|
| `efo.owl` | 376,337,090 | 376,337,090, identical |
| `efo-hermit.owl` | 376,337,090 | 376,338,275 |
| `hermit-check/only_in_efo-hermit.tsv` | 52 | 1,017 |
| `hermit-check/only_in_efo.tsv` | 52 | 52, identical |
| `hermit-vs-elk.txt` | 13,897 | 15,397 |

Six axioms show the fault: ROBOT 1.9.7 misses the relation in three runs of three, 1.9.6 and
1.9.8 miss it too, and all three find it once a property has another IRI. #284 was closed on
25 December with the decision to keep owlmake's complete answer. The rule in `CLAUDE.md`
that a build gets the faults of the release it emulates is newer. An issue is drafted in
commit `8eaad5ec`.

`build/efo.owl` with `RELEASE_REASONER=HermiT` is identical on both sides (job G): that rule
takes the 15 out again.

## The files that differ

ROBOT was run again on the same input for all of them but the last and `nuclear_strike`, on
make's own tree. It differs from itself in the same ways. None is a defect of owlmake.

| file | what differs | ROBOT against itself |
|---|---|---|
| `efo-edit.owl` after `remove-defs-no-genus` (A) | the numbers of the 14 unnamed nodes, and the label of `RO:0002160` in one comment | 4 runs: 4 orders of the numbers, both labels |
| `build/efo-edit-functional.owl` (C) and `efo-edit.owl` after `nuclear_strike` (F) | 1 line each: the same comment | 2 runs of the first gave one label; the 4 runs above gave both |
| `reports/report-measurement-is-about.tsv` (C) | the order of its rows; the query has no `ORDER BY` | 3 runs: 3 orders |
| `build/label-synonym-data.tsv` (E) | the order of its rows; no `ORDER BY` | 3 runs: 3 orders |
| `efo.obo` and `build/efo.obo` (E) | 6,573 of 1,527,637 lines: 6,545 in the comment after `!`, nearly all in which label of `RO:0002314` it gives, and 28 `synonym:` lines in another order. Without the comments the lines are the same | 3 runs: 26 to 6,579 lines differ, in the same ways |
| `components/d2p_mondo-owl.ttl` (F) | the order of its statements; the same 2,419 triples and 1,116 annotated axioms | 3 runs: 3 orders |
| `build/bubastis_diff.txt` (G) | line 2, the time the jar ran | not run again |

The first of them is the difference that the first run of the day left without a verdict.

## Other values of the variables

- `RELEASE_REASONER=HermiT build/efo.owl`: identical.
- `release_notes` without a `RELEASE_DATE`: the notes are identical, and carry today's date
  where the committed ones have 17 December.
- `release_notes PREVIOUS_VERSION=3.95.0`: EFO's script stops on both sides with the same
  message, that `MONDO_0004573` is gone and not obsolete upstream.
- `feature_diff` starts a make with `IMP=false PAT=false -B`: all 8 files identical. Master
  is the commit measured, so the diffs compare EFO with itself.

## What fails on both sides

- `build/fbbt-self-xref.txt` and `remove-fbbt-self-xref`: EFO has not the query they name.
- `components/disease_to_phenotype.owl`, `…_merged.owl`, `…_merged_signature.tsv` and
  `components/legal_diseases.txt`: they need Monarch's `hpoa.ttl`, whose address answers 404.
  The first was run and fails on both sides, on the error page. The others need the same file
  and were not run.

## A run that stopped itself

The first `om make hermit_check` ended after a minute with status 137: owlmake stops when the
machine has less than 2 GB of free memory, and the make jobs beside it had taken the rest. The
run was repeated and is not counted. It left a folder `.owlmake-work-…` in `src/ontology`.

## Not measured

- **A changed input file**: an edit to `efo-edit.owl`, a template or a term list after the plan
  was written, compared with make. The first run of the day built such a tree with owlmake alone.
- **`allocate-definitive-ids` with temporary IDs to allocate**: EFO has none at this commit.
- **The workflow lines on `6d541234` as they stand.** They were measured on `5caa938a`. Their
  files are among those of jobs E and G, but for the `efo-edit.owl` that
  `allocate-definitive-ids` writes.
- **The 20 pattern names**, beyond the names above.

## The 109 targets

† marks the 19 that both `make -n` and `om make -n` refuse in a clean checkout, for want of a
mirror; the two agree on the other 90 as well. *First run* is the one of the next part.

| target | result | job | dev |
|---|---|---|---|
| `all` † | every file of `all` as below | E | `6d541234` |
| `all_components` | its files, below | C, E | `6d541234` |
| `all_diffs` | its files, below | first run | `5caa938a` |
| `all_gwas` | its file, below | C, E | `6d541234` |
| `all_imports` † | its 28 files, below | E | `6d541234` |
| `all_reports` | its 7 files identical | E | `6d541234` |
| `allocate-definitive-ids` | its file identical | first run | `5caa938a` |
| `build/bubastis_diff.txt` | line 2 only, the time EFO's jar ran | G | `6d541234` |
| `build/class-labels.tsv` | identical | G | `6d541234` |
| `build/efo-base.owl` | identical | E | `6d541234` |
| `build/efo-edit-functional.owl` | different in 1 line; ROBOT varies in it | C | `6d541234` |
| `build/efo-hermit.owl` | **different**, 15 relations more | B | `6d541234` |
| `build/efo-previous.owl` | identical | G | `6d541234` |
| `build/efo.json` | identical | E | `6d541234` |
| `build/efo.obo` | same statements, other order and labels; ROBOT varies | E | `6d541234` |
| `build/efo.owl` | identical | B, E, F, G | `6d541234` |
| `build/elk_pruned.owl` | identical | B, E, F, G | `6d541234` |
| `build/fbbt-self-xref.txt` | fails on both sides: EFO has no such query | C | `6d541234` |
| `build/label-synonym-data.tsv` | same rows in another order; ROBOT varies | E | `6d541234` |
| `build/mondo-mirror-obsoletes.tsv` | identical | G | `6d541234` |
| `build/previous-obsoletes.tsv` | identical | G | `6d541234` |
| `check_mondo_obsoletes` | its report identical | E | `6d541234` |
| `components/disease_to_phenotype.owl` † | fails on both sides: `hpoa.ttl` is gone from its address (404) | F | `6d541234` |
| `components/disease_to_phenotype_merged.owl` † | not run: needs `hpoa.ttl`, which is gone from its address (404) | | `6d541234` |
| `components/disease_to_phenotype_merged_signature.tsv` † | not run: needs `hpoa.ttl`, which is gone from its address (404) | | `6d541234` |
| `components/dl_entailments.owl` | identical | C, E | `6d541234` |
| `components/efo_foreign_preserve_terms.txt` | identical | C, F | `6d541234` |
| `components/efo_hancestro.owl` † | identical | F | `6d541234` |
| `components/efo_terms.txt` | identical | C, F | `6d541234` |
| `components/efo_uberon.owl` | identical | C, F | `6d541234` |
| `components/gwas_import.owl` | identical | C, E | `6d541234` |
| `components/gwas_template.owl` | identical | E | `6d541234` |
| `components/import_replaced_by.owl` | identical | C, E | `6d541234` |
| `components/legal_diseases.txt` † | not run: needs `hpoa.ttl`, which is gone from its address (404) | | `6d541234` |
| `components/subclasses.owl` | identical | C, E | `6d541234` |
| `edit_diff` | its files, below | C | `6d541234` |
| `efo_edit_git_diff.txt` | identical | C | `6d541234` |
| `efo_edit_robot_diff.txt` | identical | C | `6d541234` |
| `feature_diff` | its files, below | D | `6d541234` |
| `feature_diff_md` | its files, below | D | `6d541234` |
| `foreign_axiom_diff` † | its files, below | F | `6d541234` |
| `foreign_axioms` † | its files, below | F | `6d541234` |
| `gh_actions` | its files as `qc` and `build/efo.owl` | first run | `5caa938a` |
| `hermit_check` | **passes with make, fails with owlmake** | B | `6d541234` |
| `imports/chebi_import.owl` | identical | E | `6d541234` |
| `imports/chebi_terms.txt` | identical | E | `6d541234` |
| `imports/cl_import.owl` | identical | E | `6d541234` |
| `imports/cl_terms.txt` | identical | E | `6d541234` |
| `imports/ecto_import.owl` | identical | E | `6d541234` |
| `imports/ecto_terms.txt` | identical | E | `6d541234` |
| `imports/fbbi_import.owl` | identical | E | `6d541234` |
| `imports/fbbi_terms.txt` | identical | E | `6d541234` |
| `imports/fbbt_import.owl` | identical | E | `6d541234` |
| `imports/fbbt_terms.txt` | identical | E | `6d541234` |
| `imports/go_import.owl` | identical | E | `6d541234` |
| `imports/go_terms.txt` | identical | E | `6d541234` |
| `imports/gsso_import.owl` | identical | E | `6d541234` |
| `imports/gsso_terms.txt` | identical | E | `6d541234` |
| `imports/hancestro_import.owl` † | identical | E | `6d541234` |
| `imports/hancestro_terms.txt` | identical | E | `6d541234` |
| `imports/hp_import.owl` | identical | E | `6d541234` |
| `imports/hp_terms.txt` | identical | E | `6d541234` |
| `imports/mondo_import.owl` | identical | A, B, C, D, E, F, G | `6d541234` |
| `imports/mondo_terms.txt` | identical | A, B, E, F, G | `6d541234` |
| `imports/oba_import.owl` † | identical | E | `6d541234` |
| `imports/oba_terms.txt` | identical | E | `6d541234` |
| `imports/obi_import.owl` | identical | E, F | `6d541234` |
| `imports/obi_terms.txt` | identical | E, F | `6d541234` |
| `imports/pr_import.owl` † | identical | E | `6d541234` |
| `imports/pr_terms.txt` | identical | E | `6d541234` |
| `imports/uberon_import.owl` † | identical | E | `6d541234` |
| `imports/uberon_terms.txt` | identical | E, F | `6d541234` |
| `label_synonym_dup_check` | its report identical | E | `6d541234` |
| `master-efo-edit.owl` | identical | C | `6d541234` |
| `mirror/mondo.owl` | identical | A, B, C, D, E, F, G | `6d541234` |
| `normalize_src` | its file identical | first run | `5caa938a` |
| `nuclear_strike` † | rewrites `efo-edit.owl`: different in 1 line; ROBOT varies in it | F | `6d541234` |
| `qc` | its files, below | E | `6d541234` |
| `qc/current_efo.owl_entities.txt` | identical | first run | `5caa938a` |
| `qc/diff_efo-hancestro.txt` † | identical | F | `6d541234` |
| `qc/diff_efo-uberon.txt` | identical | C, F | `6d541234` |
| `qc/diff_efo.owl_entities.txt` | identical | first run | `5caa938a` |
| `qc/diff_efo.owl_latest_release.txt` | identical | first run | `5caa938a` |
| `qc/efo_no_hancestro.owl` † | identical | F | `6d541234` |
| `qc/efo_no_uberon.owl` | identical | C, F | `6d541234` |
| `qc/hancestro_terms.txt` † | identical | F | `6d541234` |
| `qc/latest_efo.owl_entities.txt` | identical | first run | `5caa938a` |
| `qc/uberon_consider_terms.txt` † | identical | F | `6d541234` |
| `qc/uberon_current_terms.txt` | identical | F | `6d541234` |
| `qc/uberon_diff.txt` † | writes no file; the 4,641 IRIs it prints are identical | F | `6d541234` |
| `qc/uberon_terms.txt` | identical | F | `6d541234` |
| `release` | its 4 files, below | E | `6d541234` |
| `release_notes` | the notes and the 7 files they are made from: 1 line differs, a time | G | `6d541234` |
| `remove-defs-no-genus` | **different**: numbers and a label ROBOT varies in | A | `6d541234` |
| `remove-fbbt-self-xref` | fails on both sides: EFO has no such query | first run | `5caa938a` |
| `reports/report-defs-without-genus-no-isabout.tsv` | identical | C | `6d541234` |
| `reports/report-defs-without-genus.tsv` | identical | C | `6d541234` |
| `reports/report-measurement-is-about.tsv` | same rows in another order; ROBOT varies | C | `6d541234` |
| `reports/report-uniprot-efo-map.tsv` | identical | E | `6d541234` |
| `reports/robot_diff.md` | identical | D | `6d541234` |
| `reports/robot_diff.txt` | identical | D | `6d541234` |
| `reports/robot_reasoned_diff.md` | identical | D | `6d541234` |
| `reports/robot_reasoned_diff.txt` | identical | D | `6d541234` |
| `sparql_test` | passes its 11 checks on both sides | E | `6d541234` |
| `tmp/efo-branch-reasoned.owl` | identical | D | `6d541234` |
| `tmp/efo-branch.owl` | identical | D | `6d541234` |
| `tmp/efo-master-reasoned.owl` | identical | D | `6d541234` |
| `tmp/efo-master.owl` | identical | D | `6d541234` |
| `trait_reports` | its files, below | C | `6d541234` |

# 30 December 2026, first run (dev 5caa938a)

This run was stopped early. The second run, above, did what it left.

## Result

**As far as it was measured, EFO builds from the plan file alone.** Every `make`
line of EFO's three GitHub workflows runs to its end with `om make`, with the
Makefile and every other build file out of the tree. So does the release path,
`make release` and `make all_diffs`. The files are the same as make's, but for:

- three files that ROBOT or a clock writes differently on every run
  (`build/label-synonym-data.tsv`, `build/bubastis_diff.txt`, `efo.obo`);
- `efo-edit.owl` as `remove-defs-no-genus` rewrites it, where 11 unnamed nodes
  carry each other's numbers. The second run shows that ROBOT does not repeat its own
  numbers there.

A person who switched would notice that the QC job takes under 4 minutes where
make takes over 10. No new owlmake defect was found, and no issue was drafted.
58 of the 109 targets were not compared in this run, `hermit_check` among them.

## What was measured

| | |
|---|---|
| owlmake | dev `5caa938aa19a6d9a19781f1b2d88fe26256ce765` (om 0.5.0, `cargo build --profile fast`, sha256 `12ca25fada909b86…`) |
| EFO | `00dd3dc2d2e73fccb205f42ed70319fb950cd2ca`, the head of master, and the commit measured on 25 December |
| ODK | the same images as on 25 December: `obolibrary/odkfull:v1.5.1` (`sha256:1c5394d0b19d…`), and `v1.6` (`sha256:b8fc72dcd7e0…`) for `allocate-definitive-ids.yml` |
| MONDO | the 2026-12-01 release, which is still the latest |

The binary was built from a clean checkout of that commit. It was also seen to do
what the last two commits on dev added: `om kgx transform -i … -f …` (#1232), and
refusing `om make all` in a build without that target (#1231).

The method is that of 25 December, below, with these differences:

- More was taken out of the om tree: `Makefile`, `neoplasm.Makefile`,
  `get_mirrors.sh`, `odk.sh`, `bubastis.sh`, `oboconverter.sh`,
  `ontology-config.json`, `Dockerfile`, `deployment.yml`, `.travis.yml`,
  `.gitlab-ci.yml` and `.github`: 24 files. A comparison shows them as deleted on
  the om side.
- The lines outside the workflows ran with `ROBOT_JAVA_ARGS=-Xmx7G`, one make
  build beside one om build. The workflow lines ran one at a time.
- The Java on the om side is the one of the v1.5.1 image, 11.0.22. It ran once in
  all, for EFO's bubastis jar. No step reached a ROBOT.
- `scripts/compare_trees.py` compared the trees.

## The targets

`om make --list-targets` prints 129 names, 109 of them concrete, and the same with
and without the Makefile. `make -n NAME` and `om make -n NAME` agree on all 109:
90 can be built in a clean checkout, and 19 are refused by both for the same
reason, a mirror that no rule makes. The 40 names of 25 December that make does not
know or cannot make from a pattern are gone from the list.

Of the 109:

| | |
|---|---:|
| run on both sides, and their files compared | 32 |
| refused by both, as `make -n` and `om make -n` say | 19 |
| not compared | 58 |

## The counts

*Carried* counts the committed files that neither side wrote and both still hold.
That is no agreement.

| lines | written by both | identical | different | carried |
|---|---:|---:|---:|---:|
| A: `qc.yml` | 16 | 15 | 1 | 251 |
| B: `release-notes-check.yml` | 21 | 19 | 2 | 251 |
| C: `allocate-definitive-ids.yml` | 5 | 5 | 0 | 259 |
| **the workflow lines** | **42** | **39** | **3** | |
| D1: `release`, `qc/current_efo.owl_entities.txt`, `qc/uberon_current_terms.txt`, `all_diffs` | 18 | 16 | 2 | 257 |
| `imports/mondo_import.owl`, then `normalize_src` | 5 | 5 | 0 | 259 |
| `imports/mondo_import.owl`, then `remove-fbbt-self-xref` | 4 | 4 | 0 | 260 |
| `imports/mondo_import.owl`, then `remove-defs-no-genus` | 5 | 4 | 1 | 259 |

- The only file om alone wrote is the plan, `owlmake.yaml`. No working folder is
  left in the tree.
- `sparql_test` passes its 11 checks on both sides, and the drift check of
  `release-notes-check.yml` passes on both trees.
- `normalize_src`, `remove-fbbt-self-xref` and `remove-defs-no-genus` in a clean
  checkout fail on both sides: `efo-edit.owl` imports `imports/mondo_import.owl`,
  which is not there. Neither side writes a file.
- After the MONDO import, `remove-fbbt-self-xref` fails on both sides, since EFO
  has no `../sparql/remove-fbbt-xrefs.ru`.
- A name of the list that is a file in neither tree of a job is a target that names
  an action, or one that no line of that job asks for.

## The files that differ

- **`build/label-synonym-data.tsv`** (A and B, 38,791,417 bytes on both sides). The
  query has no `ORDER BY`. All four files hold the same 273,939 lines. ROBOT's two
  files, of A and of B, are in different orders. owlmake's two are identical.
- **`build/bubastis_diff.txt`** (B, 66,865 bytes on both sides). Line 2 alone, the
  time EFO's jar ran.
- **`efo.obo`** and its copy `build/efo.obo` (D1, 93,169,905 bytes from make and
  93,124,069 from om). 6,572 of 1,527,645 lines differ. 6,548 differ only in the
  comment after `!`, nearly all in which of the two labels of `RO:0002314` it
  gives. The other 24 are `synonym:` lines in another order. Without the comments
  the two files hold the same lines. On 25 December four runs of ROBOT over one
  file differed among themselves in the same two ways; that was not repeated.
- **`efo-edit.owl` after `remove-defs-no-genus`** (40,607,464 bytes on both sides).
  22 lines differ, and only in the number of an unnamed node (`_:genid…`): 11 of
  the 14 nodes are numbered in another order. Each node has the same statements on
  both sides. ROBOT was run once here; see the second run.

EFO's plan states `emulate_robot_version: 1.9.7` and no ODK release. No difference
above is one where ROBOT loses something.

## Then and now

| | 25 December | 30 December |
|---|---|---|
| dev | `3de70e6b` | `5caa938a` |
| workflow lines: written by both / identical | 42 / 39 | 42 / 39 |
| release path (D1): written by both / identical | 18 / 16 | 18 / 16 |
| concrete names listed that make cannot build | 59 of 149 | 19 of 109, all refused by `om make -n` too |
| `owlmake.yaml` | 60,476 bytes | 42,671 bytes |
| `[Instance]` stanzas in `efo.obo` that ROBOT does not write | 19 | 0 |
| banner comments in `efo-edit.owl` that name an entity by another label | 69 | 0 |
| a target that loads `efo-edit.owl` without the MONDO import | om built the import, make failed | both fail |
| `make all` in a clean checkout | om downloaded mirrors, make stopped | both stop, by `make -n` and `om make -n` |
| working folders left in the tree | `.owlmake-odk-tmp/`, `.omcache/` | none |

Time and peak memory:

| line | make | om | om on 25 December |
|---|---|---|---|
| A1 / A2 | 0:02 / 10:23, 6.8 GB | 0:06 / 3:52, 3.6 GB | 0:05 / 7:26, 4.7 GB |
| B1…B5 | 0:02, 2:10, 2:14, 4:17, 6:03 (peak 7.2 GB) | 0:03, 0:35, 0:52, 1:51, 2:29 (peak 6.8 GB, in the line that runs bubastis's Java) | 0:06, 0:46, 1:34, 2:41, 4:04 (peak 7.4 GB) |
| C1 / C2 | 2:37 / 1:01 | 0:33 / 0:43 | 0:48 / 2:12 |

# 25 December 2026

What this part calls a difference for the owner, or not fixed, is as it was on that
day. #193, #283, #285, #287, #288 and #289 have been closed since.

Part 1 of #172: EBISPOT/efo built by `make` in ODK and by `om make` from
`owlmake.yaml` alone, with every output file compared byte for byte.

## Summary

- **The workflow lines.** EFO's three GitHub workflows run 9 `make` lines in 3
  CI jobs. Each job was run in ODK, and with `om make` from the plan alone
  (Makefile moved out of the tree). 42 files were written in both trees; 39 are
  byte-identical. They include `build/efo.owl` (376,337,090 bytes), the MONDO
  import, every QC report, the release notes and the rewritten
  `efo-edit.owl`. The other 3 show no owlmake defect.
  `build/label-synonym-data.tsv` (in two jobs) comes from a query with no
  `ORDER BY`, and ROBOT does not reproduce its own row order: 5 runs over one
  `build/efo.owl` gave 5 orders. `build/bubastis_diff.txt` differs only on
  line 2, the wall-clock time EFO's own bubastis jar writes. Every line was
  taken as written, including `RELEASE_DATE="17th December 2026"` (#151) and
  `ROBOT="robot --catalog catalog-v001.xml"` (#153). The same holds with this
  branch's binary.
- **Beyond the workflow lines.** `om make --list-targets` prints 169 names, 149
  of them concrete. GNU make can build 90 of the 149 in a clean checkout. The
  59 it cannot are #137 (13 in the issue). The targets make can build and no
  workflow line builds were measured in fresh trees: the release artefacts,
  components, reports, diffs, the rewrites of `efo-edit.owl`, the import term
  lists and modules. Of the release artefacts, `efo.owl`, `efo.json` and
  `efo-base.owl` are identical; `efo.obo` is not (see the D1 notes below).
- **Fixed on this branch.** Each fix has a test seen failing without it, and
  each was re-measured on EFO.
  1. owlmake refused `--catalog catalog-v001.xml` on `merge`, `remove` and
     `query` where make ran it (1e4b184).
  2. owlmake kept a target made from the rule-fetched MONDO mirror after the
     mirror changed (fc3ab58).
  3. owlmake never made a missing intermediate when the target needing it was
     remade for another reason. On EFO an empty diff matched make's only by
     accident (a1bee45).
  4. owlmake did not name an `--update` file that could not be read
     (632d100).
- **Found, not fixed.** For an entity with several labels, owlmake picks a
  different one than ROBOT does for the `# Class: … (label)` comments of a
  functional-syntax file, in 12 cases where ROBOT gave the same answer three
  times out of three.
- **For the owner** (no clear right answer, or a CLAUDE.md rule would change):
  - owlmake fetches the mirrors `get_mirrors.sh` lists and rebuilds committed
    import modules from them, where make has no rule and stops or leaves the
    file alone.
  - owlmake builds the edit file's import closure before a recipe that loads
    `efo-edit.owl`, where make fails.
  - `efo.obo` carries 19 `[Instance]` stanzas that EFO's ROBOT 1.9.7 never
    writes.
  - The plan states an `ontology_iri` that EFO never uses.
- **Reproduced** (#1262): ROBOT's HermiT misses 15 subsumptions that EFO entails,
  and EFO's release leaves them out. Under the `emulate_robot_version: 1.9.7` of
  EFO's plan owlmake misses them too, and `hermit_check` passes (item 7 below).

## What was measured

| | |
|---|---|
| EFO | `00dd3dc2d2e73fccb205f42ed70319fb950cd2ca`, master head: the merge of #2882, release 3.97.0 |
| owlmake | dev `3de70e6b57ff9188371afc42b5552169965956c8` (om 0.5.0, `cargo build --profile fast`, sha256 `123beae78522f731…`). This branch: `a1bee45` (sha256 `a5a35e81e36c3731…`) re-measured the CI jobs; `632d100` changes only the message of fix 4 |
| ODK | `obolibrary/odkfull:v1.5.1` (`sha256:1c5394d0b19d…`) for `qc.yml`, `release-notes-check.yml` and every line outside the workflows; `obolibrary/odkfull:v1.6` (`sha256:b8fc72dcd7e0…`) for `allocate-definitive-ids.yml` |
| ROBOT | EFO's Makefile runs its own `bin/robot`, that is `bin/robot.jar`, ROBOT 1.9.7, not the image's. Only `allocate-definitive-ids` overrides it, with the image's `robot` (1.9.8 with the kgcl plugin) |
| make side | the image: GNU Make 4.3, Java 11.0.22, Python 3.10.12 |
| om side | the host: Python 3.13.18. A `java` shim on `PATH` logs every Java process a step starts and runs Java 11.0.33. EFO's `bin/bubastis_1_3.jar` does not start under the host's Java 21 (`InaccessibleObjectException`); that first run is kept in the logs. The only Java process the shim saw in any run was the bubastis jar, once in each run of job B; no step reached a ROBOT. |

**Method.**
- One checkout of 00dd3dc (`git clone --shared`, then `git checkout`). Every
  tree is a `cp -a` copy of it, so both sides start from the same files with
  the same modification times. make's decisions depend on those times:
  `imports/mondo_terms.txt`, for one, is older than the lists it is made from,
  so both sides make it again.
- Both sides build at the same absolute path, `/work/src/ontology`. ODK runs
  with the tree mounted at `/work`, as CI and `odk.sh` do. om runs with the
  tree bind-mounted at `/work` (re-measurements in a private mount namespace).
- Each CI job runs in a fresh tree, as CI checks out afresh for each job. The
  lines of a job run in the workflow's order and stop at the first failure, as
  the workflow's `sh -e` steps do. The ODK side of a job ran first, then the om
  side.

**The om side.**
1. `om make --plan-only --regenerate` in `src/ontology`. It writes
   `owlmake.yaml` at the repository root; the plan came out byte-identical in
   every fresh tree.
2. `src/ontology/Makefile` moved out of the tree. EFO has no `<id>-odk.yaml`
   and no `<id>.Makefile`, and the Makefile does not include
   `neoplasm.Makefile`.
3. Each line with `om make` in place of `make`, every target and every
   `NAME=value` unchanged.

**Classification.**
- A file is *written* by a side when its modification time is later than the
  checkout (2026-12-19T00:36:04.6Z).
- Every path in either tree is compared. It is written by both and identical,
  written by both and different, written by one side only, deleted, or
  *carried*. A carried file was written by neither side, and both hold the
  checkout's bytes, which is no agreement.
- The comparison set is every file either side wrote, plus the concrete names
  `om make --list-files` prints.

## The workflow lines

| job | workflow, job, image | line | environment |
|---|---|---|---|
| A1 | `qc.yml` `ontology_qc`, odkfull:v1.5.1 | `make mirror/mondo.owl` | |
| A2 | | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' ROBOT_JAVA_ARGS=-Xmx6g gh_actions` | `DEFAULT_BRANCH=master` |
| B1 | `release-notes-check.yml` `release_notes_consistency`, odkfull:v1.5.1 | `make mirror/mondo.owl` | |
| B2 | | `make ROBOT_JAVA_ARGS=-Xmx6G imports/mondo_import.owl` | |
| B3 | | `make ROBOT_JAVA_ARGS=-Xmx6G build/efo.owl` | |
| B4 | | `make ROBOT_JAVA_ARGS=-Xmx6G all_reports label_synonym_dup_check` | |
| B5 | | `make ROBOT_JAVA_ARGS=-Xmx6G release_notes PREVIOUS_VERSION="3.96.0" RELEASE_DATE="17th December 2026"` | |
| C1 | `allocate-definitive-ids.yml` `assign_ids`, odkfull:v1.6 | `make imports/mondo_import.owl` | `ROBOT_PLUGINS_DIRECTORY=/tools/robot-plugins` |
| C2 | | `make allocate-definitive-ids ROBOT="robot --catalog catalog-v001.xml"` | same |

Notes on the lines:
- `copilot-setup-steps.yml` runs no `make`. `.travis.yml` (`make all`) and
  `.gitlab-ci.yml` (`make all_imports`, `make`) are not GitHub workflows.
- B5's values are what the workflow computes on the release PR (#2882). Its
  base `origin/master` was 233d53c, whose `version.txt` is 3.96.0, and the
  committed notes say `Date Released: 17th December 2026`.
- C's workflow first curls the latest MONDO base into `mirror/mondo.owl`. That
  step is not a make line, so the file was downloaded once and copied into
  both trees after the checkout, as curl would write it. It is byte for byte
  the 2026-12-01 release the pin names.
- At this commit `efo-edit.owl` holds no `EFO_099` temporary IDs, so CI's
  guard would skip C1 and C2. They were run anyway, as the lines are written.

## Results: the workflow lines

Sizes are in bytes; *make* is the ODK side. Every line exited 0 on both sides
(job B on the om side once the shim ran Java 11).

### A: `qc.yml`

| file | make | om | verdict | note |
|---|---:|---:|---|---|
| `build/efo.owl` | 376,337,090 | 376,337,090 | identical | |
| `build/elk_pruned.owl` | 4,484 | 4,484 | identical | |
| `build/label-synonym-data.tsv` | 38,791,417 | 38,791,417 | **different** | same 273,939 lines in another order; see below |
| `imports/mondo_import.owl` | 154,866,636 | 154,866,636 | identical | |
| `imports/mondo_terms.txt` | 569,989 | 569,989 | identical | rebuilt from the checkout's lists on both sides |
| `iri_dependencies/mondo_exclude.txt` | 152,433 | 152,433 | identical | the recipe appends to this committed file and sorts it |
| `mirror/mondo.owl` | 240,206,702 | 240,206,702 | identical | |
| `reports/basic-report.tsv` | 18,348,278 | 18,348,278 | identical | |
| `reports/class-count-by-prefix.tsv` | 432 | 432 | identical | |
| `reports/edges.tsv` | 23,345,820 | 23,345,820 | identical | |
| `reports/label-synonym-duplicates.tsv` | 689,101 | 689,101 | identical | |
| `reports/mondo_obsolete_import_check.tsv` | 53,652 | 53,652 | identical | |
| `reports/obsolete_gwas.tsv` | 86,625 | 86,625 | identical | |
| `reports/obsoletes.tsv` | 878,447 | 878,447 | identical | |
| `reports/synonyms.tsv` | 56,234,095 | 56,234,095 | identical | |
| `reports/xrefs.tsv` | 13,682,929 | 13,682,929 | identical | |

16 files written by both sides: 15 identical, 1 different; 274 carried.
`sparql_test` passed all 11 checks on both sides and wrote no violation file.
Paths are under `src/ontology/`.

### B: `release-notes-check.yml`

| file | make | om | verdict | note |
|---|---:|---:|---|---|
| `ExFactor Ontology release notes.txt` (root) | 85,359 | 85,359 | identical | 38 added, 192 changed, 125 obsoleted |
| `build/bubastis_diff.txt` | 66,865 | 66,865 | **different** | line 2 only; see below |
| `build/class-labels.tsv` | 8,105,427 | 8,105,427 | identical | |
| `build/efo-previous.owl` | 376,112,876 | 376,112,876 | identical | fetched (v3.96.0 release asset) |
| `build/efo.owl` | 376,337,090 | 376,337,090 | identical | |
| `build/elk_pruned.owl` | 4,484 | 4,484 | identical | |
| `build/label-synonym-data.tsv` | 38,791,417 | 38,791,417 | **different** | as in A |
| `build/mondo-mirror-obsoletes.tsv` | 358,991 | 358,991 | identical | |
| `build/previous-obsoletes.tsv` | 868,197 | 868,197 | identical | |
| `imports/mondo_import.owl`, `imports/mondo_terms.txt`, `iri_dependencies/mondo_exclude.txt`, `mirror/mondo.owl` | as in A | as in A | identical | |
| `reports/` (8 files as in A, less `mondo_obsolete_import_check.tsv`) | as in A | as in A | identical | |

21 files written by both sides: 19 identical, 2 different; 274 carried. The
workflow's own check, `git diff --exit-code -- "ExFactor Ontology release
notes.txt" src/ontology/reports/`, passes on both trees: the regenerated notes
and reports equal the committed ones.

### C: `allocate-definitive-ids.yml`

| file | make | om | verdict | note |
|---|---:|---:|---|---|
| `efo-edit.owl` | 38,664,830 | 38,664,830 | identical | rewritten by `kgcl:mint` (nothing to allocate) and `convert` |
| `imports/mondo_import.owl` | 154,866,636 | 154,866,636 | identical | |
| `imports/mondo_terms.txt` | 569,989 | 569,989 | identical | |
| `iri_dependencies/mondo_exclude.txt` | 152,433 | 152,433 | identical | |
| `mirror/mondo.owl` | 240,206,702 | 240,206,702 | identical | written by the workflow's curl step, not by a make line |

5 files written by both sides, all identical; 282 carried. The rewritten
`efo-edit.owl` differs from the committed file in the order of 14 anonymous
`rdf:Description` blocks, the same on both sides: the reordering the
workflow's comment describes.

### Why the three differing files differ

- **`build/label-synonym-data.tsv`** (A, B).
  - `label-synonym-dup-extract.sparql` has no `ORDER BY`; it is the only
    query of these jobs without one. Both sides hold the same multiset of
    273,939 lines.
  - ROBOT 1.9.7 run five times over one `build/efo.owl` wrote five different
    orders: A's and B's builds, which are identical, plus three more runs of
    the recipe's command on A's. The orders differ pairwise in 7,996 to 8,434
    lines.
  - owlmake's two runs agree with each other, and differ from ROBOT's first in
    4,840 lines.
  - `reports/label-synonym-duplicates.tsv`, made from it, is identical.
- **`build/bubastis_diff.txt`** (B). Identical but for line 2: `Diff date:
  2026/12/19 01:11:37` against `01:29:18`, the times EFO's bubastis jar ran.
  Its inputs, `build/efo-previous.owl` and `build/efo.owl`, are identical.

### Files only one side writes

- `owlmake.yaml`, the plan: 60,880 bytes on dev, 60,476 with fix 1.
- `src/ontology/.owlmake-odk-tmp/`, owlmake's working directory, with a
  `.gitignore` that ignores everything in it. A's `sparql_test` leaves
  `verify-chain-in.ofn` there (171,219,268 bytes) with its cache stamp.
- `src/ontology/Makefile` is absent on the om side because it was moved out.

### Time and memory

| line | make | om |
|---|---|---|
| A1 / A2 | 0:09 / 9:11, 6.7 GB | 0:05 / 7:26, 4.7 GB |
| B1…B5 | 0:09, 1:58, 1:57, 3:44, 4:47 (peak 6.7 GB) | 0:06, 0:46, 1:34, 2:41, 4:04 (peak 7.4 GB, bubastis's Java) |
| C1 / C2 | 1:41 / 0:36 | 0:48 / 2:12 |

### Re-measured with this branch

Jobs A and B with `a1bee45`, against the same ODK trees: the same verdicts. A
has 15 identical and the same unordered table. B has 19 identical, the same
two explained differences, and the drift check passes. owlmake's
`label-synonym-data.tsv` is byte-identical across dev and the branch.
Job C was run again on both sides, ODK and `a1bee45`, each in a fresh tree: the
same 5 files, all identical.

## Beyond the workflow lines

### The surface, and #137

`om make --list-targets` prints 169 names: 20 patterns and 149 concrete names.
For each concrete name, `make -n NAME` in a clean checkout in odkfull:v1.5.1
says that 90 can be built and 59 cannot ("No rule to make target"):

| kind | count | why make cannot build it |
|---|---:|---|
| `mirror/<id>.owl` (all imports but mondo) | 13 | no rule; the files come from `get_mirrors.sh`, which no target runs |
| `mirror-<id>` | 14 | no such name anywhere in EFO's configuration |
| `imports/<id>_bot.owl` (chebi, cl, ecto, fbbi, fbbt, go, gsso, hp, oba, obi, uberon) | 11 | the pattern needs a mirror make cannot make |
| `components/d2p_{hpoa,mondo-owl}.ttl` | 2 | same; `get_mirrors.sh`'s `hpoa.ttl` URL now returns 404 |
| targets whose closure needs one of those | 19 | `all`, `all_imports`, `imports/{hancestro,oba,pr,uberon}_import.owl`, `components/disease_to_phenotype*` (3), `components/efo_hancestro.owl`, `components/legal_diseases.txt`, `foreign_axiom_diff`, `foreign_axioms`, `nuclear_strike`, `qc/diff_efo-hancestro.txt`, `qc/efo_no_hancestro.owl`, `qc/hancestro_terms.txt`, `qc/uberon_consider_terms.txt`, `qc/uberon_diff.txt` |

`make -n` running cleanly is not the same as the recipe succeeding. In a clean
checkout, every recipe that loads `efo-edit.owl` fails in ROBOT, because the
git-ignored `imports/mondo_import.owl` it imports is not there
(`UnloadableImportException`). See the owner's item 2.

### What was built, and how it compares

The concrete names make can build and no workflow line builds (71) were run in
fresh trees, grouped so that no target that rewrites `efo-edit.owl` shares a
tree with another. Make ran them in odkfull:v1.5.1 as `odk.sh` does
(`ROBOT_JAVA_ARGS=-Xmx12G`); `om make` ran from the plan alone. A failing line
did not stop the next. Results are from dev unless stated.

**D1, the release path.** In order: `release`,
`qc/current_efo.owl_entities.txt`, `qc/uberon_current_terms.txt`, `all_diffs`
(om with fix 3).

| file | make | om | verdict |
|---|---:|---:|---|
| `build/efo.owl`, and its copy at the root | 376,337,090 | 376,337,090 | identical |
| `build/efo-base.owl`, and its copy | 30,185,970 | 30,185,970 | identical |
| `build/efo.json`, and its copy | 178,390,260 | 178,390,260 | identical |
| `build/efo.obo`, and its copy | 93,169,891 | 93,131,377 | **different**, see below |
| `qc/current_efo.owl_entities.txt` | 7,826,831 | 7,826,831 | identical |
| `qc/latest_efo.owl_entities.txt` | 7,826,831 | 7,826,831 | identical (dev never made it: fix 3) |
| `qc/diff_efo.owl_entities.txt` | 0 | 0 | identical |
| `qc/diff_efo.owl_latest_release.txt` | 13,977 | 13,977 | identical |
| `qc/uberon_current_terms.txt` | 61,858 | 61,858 | identical |
| `build/elk_pruned.owl`, the MONDO import and its inputs, `mirror/mondo.owl` | | | identical |

18 files written by both sides: 16 identical, 2 different (`efo.obo` and its
copy); 280 carried. Make's first `all_diffs` failed on Java's trust store for
`--right-iri https://www.ebi.ac.uk/efo/efo.owl`, an artefact of this
container's proxy. With a trust store holding the image's CAs and the proxy's,
it was re-run in the same tree; that was the line's first successful run on
the make side.

**`efo.obo`.** ROBOT does not reproduce this file.
- Four ROBOT 1.9.7 conversions of the same `build/efo.owl` (the build, then
  the recipe's `annotate … convert --check false -f obo` three times more)
  gave four different files.
- They differ in which of `RO:0002314`'s two labels names it in the comment
  of 6,545 `relationship:` lines: "characteristic of part of" in 3 runs,
  "inheres in part of" in 1. They differ the same way for `RO:0000052` on 2
  `is_a:` lines, and in the order of 13 `synonym:` lines.
- The published 3.97.0 `efo.obo`, built from this commit's content, has
  "inheres in part of".
- Against the ROBOT run that chose as owlmake does, owlmake differs in 10
  synonym orders and 2 comments, all inside ROBOT's own variation, and in 19
  `[Instance]` stanzas. Those come from IAO and OMO individuals; no ROBOT run
  wrote any, and neither does the published file. They are owlmake's own
  convention: owner's item 3.

**D2, components, reports and diffs.** One tree, in order:
`imports/mondo_import.owl` (as EFO's ID workflow runs it first),
`all_components`, `all_gwas`, `trait_reports`, `build/fbbt-self-xref.txt`,
`build/efo-edit-functional.owl`, `components/efo_terms.txt`,
`components/efo_foreign_preserve_terms.txt`, `components/efo_uberon.owl`,
`qc/diff_efo-uberon.txt`, the 13 `imports/<id>_terms.txt` with the 9
`imports/<id>_import.owl` make leaves alone and `qc/uberon_terms.txt`,
`feature_diff`, `feature_diff_md`, `edit_diff`.

- **Identical** (29 files):
  - components: `components/subclasses.owl` (1,944,702),
    `components/import_replaced_by.owl` (29,522),
    `components/dl_entailments.owl` (13,223),
    `components/gwas_import.owl` (4,363,771), `components/efo_terms.txt`,
    `components/efo_foreign_preserve_terms.txt`, `components/efo_uberon.owl`;
  - imports: the 13 import term lists, and the MONDO import with its inputs;
  - reports and diffs: `reports/report-defs-without-genus.tsv`,
    `reports/report-defs-without-genus-no-isabout.tsv`,
    `master-efo-edit.owl`, `efo_edit_robot_diff.txt` (13,897),
    `efo_edit_git_diff.txt` (empty).
- **`reports/report-measurement-is-about.tsv`**: same 566,891 bytes, rows in
  another order. The query has no `ORDER BY`, and three ROBOT runs over one
  tree gave three different orders.
- **`build/efo-edit-functional.owl`**: 27,034,031 against 27,033,966 bytes.
  The `# Class: … (label)` banner comments name 13 entities that carry
  several labels by a different one, e.g. `OBI_0000293` "has specified input"
  vs "has_input", `OBI_0000415` "polymerase chain reaction" vs "PCR".
  - Three ROBOT runs: `RO_0002160`'s label changed in one of them, and the
    other 12 came out the same every time, against owlmake's.
  - This is a defect in owlmake's model of the order OWLAPI reads labels in,
    the same mechanism as `efo.obo`'s comments. A run of a small ontology
    holding `RO_0002314`'s annotations gives "characteristic…" when ROBOT
    reads it as functional syntax (in either line order) and "inheres…" when
    it reads it as RDF/XML. Not fixed here.
- **Fix 1** (re-measured): `qc/efo_no_uberon.owl` and
  `qc/diff_efo-uberon.txt` were refused by dev. `trait_reports` failed on dev
  where make found `reports/report-uniprot-efo-map.tsv` up to date, because
  owlmake refuses a target with a planning gap before its up-to-date test.
- **Fails on both sides**: `build/fbbt-self-xref.txt` (EFO has no
  `../sparql/remove-self-xrefs.sparql`), and `feature_diff` and
  `feature_diff_md` (their recursive `make` writes into `tmp/`, which a clean
  checkout lacks). owlmake runs the second diff of `feature_diff` after the
  first fails, by its keep-going rule for aggregate targets; make stops.
- **Owner's item 1**: for the 9 import modules make leaves alone, owlmake
  started downloading ChEBI (900 MB) to rebuild `imports/chebi_import.owl`.
  The download was stopped deliberately; the term lists before it were
  identical.

31 files written by both sides: 29 identical, 2 different (dev; the 2 files
of fix 1 are absent on dev's side); 264 carried.

**D3–D5: targets that rewrite `efo-edit.owl`**, each alone in a fresh tree,
in a clean checkout and again after `imports/mondo_import.owl`.

| target | clean checkout | after the MONDO import |
|---|---|---|
| `normalize_src` | make exits 2 (import missing); om builds the import itself and rewrites the file | both write the same 38,664,830 bytes, which differ from the committed file |
| `remove-fbbt-self-xref` | make exits 2; om builds the import, then exits 1 | both stop: EFO has no `../sparql/remove-fbbt-xrefs.ru`; om now names the file (fix 4) |
| `remove-defs-no-genus` | make exits 2; om builds the import and rewrites the file | both rewrite it: 40,607,464 against 40,607,399 bytes, the 138 lines of 69 banner comments that name a multi-labelled entity by another label (the defect found in D2, not fixed); om also leaves an untracked `src/ontology/.omcache/` (owner's item 5) |

**D6: the default goal.** `make all` in a clean checkout stops at once:
`No rule to make target 'mirror/hancestro.owl', needed by
'imports/hancestro_import.owl'`. `om make all` instead downloaded the mirrors
`get_mirrors.sh` names and rebuilt the committed import modules from them.
I stopped it during the ChEBI download, after 8 mirrors and 7 modules. The 7
modules it had rebuilt from 2026-12-19's upstream came out byte-identical to
the committed ones: `cl_import.owl` (2,274,807), `fbbt_import.owl` (201,850),
`hancestro_import.owl` (1,664,044), `hp_import.owl` (5,224,233),
`oba_import.owl` (62,147,243), `obi_import.owl` (116,879) and
`uberon_import.owl` (7,208,786). That is upstream unchanged since EFO's
release two days earlier, and owlmake's extraction reproducing ROBOT's
byte for byte. The divergence is in what runs: owner's item 1. Bare `make`
also exits 2; bare `om make` was not run.

**D7: `hermit_check`.** Measured again on 2026-12-30 with the change of #1262,
one fresh tree on each side, om from the plan alone. Both checks pass: "the
HermiT and ELK releases are identical". All six files of `build/` are
byte-identical:

| file | bytes |
|---|---|
| `efo.owl` (ELK), `efo-hermit.owl` (HermiT) | 376,337,090 each |
| `elk_pruned.owl` | 4,484 |
| `hermit-vs-elk.txt` | 13,897 |
| `hermit-check/only_in_efo-hermit.tsv`, `only_in_efo.tsv` | 52 each |

- make took 18:55 and om 8:16, with other work on the same machine.
- The plan states `emulate_robot_version: 1.9.7`, the ROBOT of EFO's own
  `bin/robot`. Measured before the change, `efo-hermit.owl` had the 15 rows of
  `src/templates/elk_pruned.csv` as well (376,338,275 bytes), which are true, and
  the check failed. That is still what a build without emulation gives.
- The recipe's `ROBOT=../../bin/robot python3 ../scripts/reasoner_hierarchy_diff.py`
  runs `$ROBOT convert` twice from inside EFO's Python script. The Java shim
  saw no Java process, so both reached owlmake's ontology command, not a
  ROBOT.

### Scenario checks

Each was run on two fresh trees with one change applied to both.

- **S2, the MONDO mirror changes.** The table and mirror were in place, then
  one obsolete class was added to the mirror; then
  `build/mondo-mirror-obsoletes.tsv` was built.
  - make ran the query again: 359,040 bytes.
  - dev kept the old table, saying "pinned (IMP=false)", though EFO has no
    IMP: 358,991 bytes.
  - Fix 2: identical, and a second run leaves it alone.
- **S3, a fresh OBI mirror** written after the checkout, as `get_mirrors.sh`
  writes it; then `imports/obi_import.owl`. Both sides make the term list,
  the ⊥-module and the module, and delete the intermediate ⊥-module: 116,879
  bytes, identical.

## Defects fixed on this branch

| commit | defect | before → after on EFO |
|---|---|---|
| 1e4b184 | A recipe's `--catalog catalog-v001.xml` on `merge`, `remove` or `query` (`components/legal_diseases.txt`, `qc/efo_no_{hancestro,uberon}.owl`, `reports/report-uniprot-efo-map.tsv`) was planned as an unsupported option, so owlmake refused targets make runs. The planner now reads `--catalog` naming the plan's own catalog; another catalog is still refused. | `qc/efo_no_uberon.owl` 39,115,969, `qc/diff_efo-uberon.txt` 254,883 and `reports/report-uniprot-efo-map.tsv` 267,378: refused → identical |
| fc3ab58 | A target the imports group keeps by default was kept whatever its age, though EFO has no `IMP`. `build/mondo-mirror-obsoletes.tsv` is made from `mirror/mondo.owl`, which a rule fetches; the import module from that mirror already followed it, the target did not. | S2: 358,991 (stale) → 359,040, identical |
| a1bee45 | A missing intermediate was skipped whenever its own prerequisites were older than the target, though the target was being remade for another reason. GNU make makes every intermediate of a target it remakes. Fixed in both prerequisite walks. | `qc/latest_efo.owl_entities.txt` never made → 7,826,831, identical; `qc/diff_efo.owl_entities.txt` empty for lack of input → empty, identical |
| 632d100 | An unreadable `query --update` file failed with a bare "No such file or directory". | `remove-fbbt-self-xref` now names `../sparql/remove-fbbt-xrefs.ru` |

The tests: `a_command_naming_the_plans_own_catalog_is_run`,
`a_table_made_from_a_mirror_with_a_rule_follows_the_mirror` and
`a_missing_intermediate_is_made_when_the_target_needing_it_is_made` in
`tests/plan_only.rs`, each with the Makefile and from the file alone, the
second also asking GNU make; `a_missing_update_file_is_named` in
`tests/cli.rs`. Each was seen failing with its fix taken out.

## Differences for the owner

1. **Mirrors no make rule fetches.** EFO fetches 13 of its 14 mirrors with
   `get_mirrors.sh`, which no target runs. Ingest reads the script, and the
   plan records each URL (`mirror_from`), a `mirror/<id>.owl` and a
   `mirror-<id>` target: 27 of the 59 names in #137.
   - In a clean checkout, `om make all` and `om make imports/chebi_import.owl`
     download those mirrors ("kept by default but absent — fetching it this
     once") and rebuild committed modules from today's upstream.
   - make stops ("No rule to make target 'mirror/hancestro.owl'") or, for
     modules made by a pattern chain, leaves the committed file alone
     ("Nothing to be done").
   - The bytes agreed today only because upstream has not moved since EFO's
     release.
   - The planner's own comment says EFO's mirrors "are never fetched by a
     build"; the executor's fetch-once path contradicts it. Making om stop
     where make stops means modelling, for a configuration of its own, which
     import rules make finds inapplicable and which it fails on. That touches
     the import-product model, so I did not guess at it.
2. **The edit file's import closure.** A recipe that loads `efo-edit.owl`
   (`normalize_src`, `remove-defs-no-genus`, `remove-fbbt-self-xref`, and in a
   clean checkout every report and component made from the edit file) needs
   `imports/mondo_import.owl`, which no prerequisite names.
   - make fails (ROBOT `UnloadableImportException`, exit 2).
   - om builds the import (fetching the MONDO mirror) and goes on.
   - EFO's own ID workflow runs `make imports/mondo_import.owl` first for this
     reason. Doing more than make is not covered by the rule "a line owlmake
     refuses where make ran is a defect". Should owlmake fail here as make
     does?
3. **`[Instance]` frames in `efo.obo`.** The plan states
   `emulate_robot_version: 1.9.7` (EFO's own `bin/robot`) and no ODK release.
   - owlmake writes `[Instance]` frames unless `emulate_odk_version` is set.
   - ROBOT 1.9.6, 1.9.7 and 1.9.8 write none, on EFO and on a 12-line
     ontology with one named individual.
   - The spec's doc for `emulate_robot_version` names EFO as a repository
     that "emulates a tool version and no release", and CLAUDE.md lists
     `[Instance]` frames among the conventions the emulation options decide.
     Should a stated ROBOT version turn them off?
4. **`ontology_iri: http://purl.obolibrary.org/obo/efo.owl`** is written into
   EFO's `use_builtin_rules: false` plan. EFO's configuration never names it
   (EFO's IRI is `http://www.ebi.ac.uk/efo/efo.owl`), and the executor reads
   the field only for merged imports, which EFO has none of. `reasoner: ELK`
   is the same shape. The ChEBI slim's plan has the same pair (#172).
5. **Working files left in the tree.** Both are by design, and make leaves
   nothing of either kind.
   - `.owlmake-odk-tmp/` stays after a build, git-ignored, with up to 171 MB
     in it.
   - `.omcache/` is the companion of an `.ofn` file owlmake writes, and has no
     `.gitignore`. `remove-defs-no-genus` writes `efo-edit.owl.ofn` and moves
     it onto `efo-edit.owl`, leaving `src/ontology/.omcache/`, which
     `git status` shows as untracked. A workflow that commits whatever the
     build changed would commit it.
6. **The Java a repository's own jar needs.** `bubastis_1_3.jar` needs a Java
   that still opens `java.lang` to reflection (11 does, 21 does not). The plan
   says `requires: [java]` and no version.
7. **HermiT's incompleteness: reproduced under emulation (#1262).** Without
   emulation `reason -r hermit` in owlmake is complete, and stays so. It writes the
   15 subsumptions EFO lists in `src/templates/elk_pruned.csv` as ones HermiT
   misses, each of a MONDO disorder under `EFO_0000524` "head and neck disorder".
   - All 15 are entailed. Each has a justification of 5 to 8 of EFO's axioms,
     such as blepharitis: its inflammation site is the eyelid, part of the
     camera-type eye, part of the orbital region, part of the head.
     Over a STAR module of the merged edit file, `om explain -r hermit` and
     ROBOT's `explain -r ELK` give the same justification for 14 of them, and
     a different one each for `MONDO_0004804`.
     From each justification alone, ROBOT 1.9.7 derives the subsumption with
     ELK, with JFact and with HermiT itself.
   - ROBOT with ELK writes all 15 on EFO. Without the pruning, its output
     (`reason -s true -m false -r ELK --equivalent-classes-allowed
     asserted-only` over the merged edit file) is byte-identical to owlmake's
     with `-r hermit`: 376,338,062 bytes.
   - ROBOT's HermiT loses them over the whole ontology. The automaton it builds
     for `EFO_0000784` drops the chain `RO_0004027 o BFO_0000050`, because
     `EFO_0000784` has a declared inverse, and whether it does depends on the
     order of a hash table over the property IRIs. In a six-axiom ontology of
     this shape (the test in `tests/cli.rs`), writing `EFO_0000784` as
     `http://x/disease_location` brings the subsumption back in ROBOT.
   - A build that emulates a release of ROBOT makes the same automata in the same
     order, and misses the same relations ("Property chains and transitive
     properties, with HermiT" in `docs/emulation.md`). EFO's plan does, so its
     `hermit_check` passes.
   - Should EFO stop emulating ROBOT 1.9.7, the check would fail until it stops
     pruning the 15 from its ELK release: the 15 rows of
     `src/templates/elk_pruned.csv` below its two header rows, which
     `src/ontology/Makefile` says to delete to let them into the release (line 337).

## Not measured, and why

- **The full release with all mirrors.** That is `./get_mirrors.sh && make`,
  EFO's documented release process and `.travis.yml`'s `make all`.
  - It is not a CI line, and make cannot run it in a clean checkout without
    the script.
  - Its inputs are today's upstream releases of 14 ontologies, including
    ChEBI (896 MB) and PR (1.28 GB, which ROBOT would have to load whole
    within 15 GB of RAM). The script's Monarch `hpoa.ttl` URL is a 404.
  - What was measured instead: the import extraction for 8 modules (D6, S3),
    and the release built from the committed imports (D1).
  - Not measured: `all_imports` from fresh mirrors on the make side (13
    modules), the ChEBI, ECTO, FBbi, GO, GSSO and PR modules, and
    `disease_to_phenotype*`.
- **The 59 names make cannot build in a clean checkout** (#137, above). Of
  those, the hancestro, oba and uberon modules and ⊥-modules were built by
  owlmake in D6 and match the committed files; nothing compares them with
  make.
- **Patterns**: `{stem}_terms_in_src`, `dump_{stem}`, `qc/latest_{stem}…` and
  the other 17 pattern names were measured only for the names above. A
  pattern has no single target to compare.
- **Bare `om make`** (D6) was not run; it is `all`.
- **In D2**, owlmake's run of the import line was stopped during its ChEBI
  download, so it never reached the 9 import modules make leaves alone, or
  `qc/uberon_terms.txt`. Make reported "Nothing to be done" for all ten.
  Neither side reached `tmp/efo-branch.owl` or `tmp/efo-branch-reasoned.owl`:
  `feature_diff` fails first, on `tmp/`.
- **`allocate-definitive-ids` with temporary IDs to allocate.** At this commit
  `efo-edit.owl` holds none, so `kgcl:mint` minted nothing on either side.

## Commands

The scripts are on the measuring host (not in this repository); every line
below is what they ran.

```sh
# one pristine checkout; every tree is a cp -a of it
git clone --shared --no-checkout <EBISPOT/efo clone> pristine
git -C pristine checkout 00dd3dc2d2e73fccb205f42ed70319fb950cd2ca

# make side, per line (CI image of the job; D lines add ROBOT_JAVA_ARGS=-Xmx12G as odk.sh does)
docker run --rm --network host -v "$TREE":/work -w /work/src/ontology \
  [-e DEFAULT_BRANCH=master | -e ROBOT_PLUGINS_DIRECTORY=/tools/robot-plugins] \
  obolibrary/odkfull:v1.5.1 /usr/bin/time -v make ARGS...

# om side
mount --bind "$TREE" /work && cd /work/src/ontology
om make --plan-only --regenerate
mv /work/src/ontology/Makefile <outside the tree>
PATH=<java shim>:$PATH /usr/bin/time -v om make ARGS...

# #137
make -n NAME        # in a fresh copy, odkfull:v1.5.1, for each concrete name of om make --list-targets

# reference repeatability
../../bin/robot query -f tsv -i build/efo.owl -q ../sparql/label-synonym-dup-extract.sparql OUT        # x3
../../bin/robot annotate -i build/efo.owl --ontology-iri http://www.ebi.ac.uk/efo/efo.owl \
  --version-iri http://www.ebi.ac.uk/efo/releases/v3.97.0/efo.owl convert --check false -f obo -o OUT  # x3
../../bin/robot convert -i efo-edit.owl -f ofn -o OUT                                                 # x2
../../bin/robot query --input efo-edit.owl --select ../sparql/measurement-is-about.sparql OUT          # x2
```

Network inputs, the same on both sides: the 2026-12-01 MONDO base (the pin),
the v3.96.0 `efo.owl` release asset, the `current` release (3.97.0) for
`all_diffs`, and `master`'s `efo-edit.owl` for `edit_diff`, which is this
commit's. Each was fetched by each side, and the fetched files are identical.
