# The repositories on ODK 1.5, built both ways

Measured on 31 December 2026 for issue #1256: can a repository that ODK 1.5, 1.5.1, 1.5.2 or
1.5.4 set up delete its `Makefile` and its ODK files today, and build with owlmake?

Of the ten repositories that were built both ways, seven can switch as they are: COB, OHD, AfPO,
COLAO, PPO, and, if their owners accept other bytes in some release files once, gallont and XPO. SLSO
cannot until pull request #1286 is merged, RBO not until #1307 is dealt with, and HsapDv and MmusDv,
which are one repository, not until #1128 is. HANCESTRO is no longer on ODK 1.5.

**The owlmake that was measured held two fixes that dev does not have:** an import is read from the
web address a catalog gives (`8d17c89d`, #1266), and files that are not UTF-8 are read (`122f2fa2`).
Both are in the draft pull request #1286, in code of its own, which was not measured here. Only SLSO
needs them: no other of these repositories has a catalog that gives a web address, or a file that is
not UTF-8 on any line that was run. Without the first fix every line of SLSO stops. Without the second
its targets stop that make a file from `slso_classes.tsv` or `slso_environments.tsv`. So SLSO waits for
#1286, and the results of the other nine hold without the fixes.

The counts are those of a release, `prepare_release`, compared file by file with what the ODK
writes.

| Repository | ODK | Can it switch today? | Same | Different | Carried | One side |
|---|---|---|---|---|---|---|
| COB | 1.5.2 | Yes | 18 | 2, both by chance | 192 | 0 |
| OHD | 1.5.2 | Yes | 17 | 6: 3 by chance, 3 for owlmake's order of the notes on three lines (#1309) | 461 | 0 |
| AfPO | 1.5.1 | Yes | 22 | 6, all by chance | 64 | 0 |
| COLAO | 1.5.1 | Yes | 12 | 3, all by chance | 122 | 0 |
| gallont | 1.5 | Yes, if other bytes in the `.obo`, `.json` and base files are accepted once | 6 | 13: 4 by chance, 9 since owlmake writes as ROBOT 1.9.6 (#1308) | 61 | 0 |
| PPO | 1.5.4 | Yes | 17 | 4, all by chance | 107 | 0 |
| RBO | 1.5.4 | Not yet: owlmake refuses its table of classes as soon as somebody edits it (#1307) | 10 | 8: 6 by chance, 2 reports with other warnings | 152 | 0 |
| SLSO | 1.5.4 | Not yet: it waits for the draft pull request #1286. The counts are with its two fixes | 21 | 7: 6 by chance, 1 report with other warnings | 137 | 0 |
| XPO | 1.5 | Yes, if other bytes in the release files are accepted once | 9 | 20: 7 by chance, 13 since owlmake writes as ROBOT 1.9.6 (#1308) | 353 | 0 |
| HsapDv, MmusDv | 1.5.4 | No: one line of `life-stages.Makefile` stops it (#1128). The counts are of a copy without that line | 66 | 3: 1 by chance, 2 reports with other warnings | 106 | 2, ROBOT's plugins |
| HANCESTRO | now 1.6.1 | Measured in `small-odk.md` | | | | |

## How

- One checkout of each repository, whose files all carry one time. Every line starts from it
  on an overlay, so nothing one line writes is there for the next.
- The reference is `make` in the ODK image of the release the repository's `Makefile` names:
  `obolibrary/odkfull` v1.5 (ROBOT 1.9.5), v1.5.1 and v1.5.2 (1.9.6), v1.5.4 (1.9.7). The
  release was built there twice, to see what the ODK writes differently by itself.
- owlmake wrote `owlmake.yaml` with `om make --plan-only --regenerate`. Then the `Makefile`,
  the `<id>.Makefile`, the `<id>-odk.yaml`, `run.sh` and `run.bat` were taken out of the tree,
  and `om make` ran the same lines in a bare `ubuntu:24.04`, which has no make, no Java and no
  ROBOT. For the runs of each target it had `rsync` and Python with pandas and rdflib as well: the
  target `prepare_initial_release` needs the first, as `owlmake.yaml` says under `requires`, and
  AfPO's own scripts the second.
- Both sides ran on one day, and got the same downloads from one cache.
- The lines are those of the repository's workflows, and `make prepare_release IMP=false
  PAT=false MIR=false` where they build no release ("release"). "Release with imports" is
  `make prepare_release`, which downloads the imports and makes them again. "Each target by
  itself" is every target `om make --list-targets` prints from the plan alone, one `make` for
  each, all in one tree. Left out there are `clean`, `public_release`, `update_docs` and
  `update_repo`, which publish or rewrite the repository.
- Every file either side wrote is compared byte for byte. **Same** are those with the same
  bytes. **Different** are the others, and each is explained below. **Carried** are the files of
  the repository that neither side wrote: they say nothing about owlmake. **One side** are files
  only one side wrote; "plugins" are ROBOT's `kgcl.jar` and `sssom.jar`, whose commands owlmake has
  itself. `prepare_release` leaves a file alone that has the right bytes already, so where owlmake
  wrote such a file again, with the same bytes, it is counted as same.
- owlmake is the code of `122f2fa2`: dev at `c1ccaf68` with the two fixes named above. It was built
  with `--profile ci` (SHA-256 `be32a9107e08…`). That the binary holds that code was seen in what it
  does: it reads the two inputs of the fixes, and the binaries of the commits before them refuse them.
  Every line of owlmake's side was run with this one binary, but for three: the targets by themselves
  of OHD and PPO are of `8d17c89d`, which has the first fix alone, and the release with imports of OHD
  is of dev at `95d3739c`, which has neither. Each `owlmake.yaml` has the same bytes as `95d3739c`
  wrote a day before.
- Machine: 4 CPUs, 16 GB of memory, no swap. Several builds ran beside each other, so the times
  are rough.

## Line by line

| Repository | Line | Same | Different, and why | Carried | One side | Exit, ODK / owlmake | Time, ODK / owlmake |
|---|---|---|---|---|---|---|---|
| COB | checks | 12 | 0 | 196 | 0 | 0 / 0 | 60 s / 1 s |
| COB | `cob_test -B` | 12 | 0 | 196 | 0 | 2 / 2 | 45 s / 5 s |
| COB | release | 18 | 2: 2 a | 192 | 0 | 0 / 0 | 68 s / 2 s |
| COB | `refresh-imports` | 0 | 0 | 196 | 0 | 0 / 0 | 0 s / 1 s |
| COB | `recreate-components` | 0 | 0 | 196 | 0 | 2 / 2 | 1 s / 1 s |
| COB | release with imports | 19 | 1: 1 a | 192 | 0 | 0 / 0 | 43 s / 2 s |
| COB | each target by itself | 88 | 4: 3 a, 1 h | 193 | 4 | 0 / 0 | 4107 s / 635 s |
| OHD | checks | 6 | 1: 1 b | 477 | 0 | 0 / 0 | 107 s / 20 s |
| OHD | release | 17 | 6: 3 a, 3 d | 461 | 0 | 0 / 0 | 247 s / 36 s |
| OHD | release with imports | 52 | 7: 4 a, 3 d | 449 | 0 | 0 / 0 | 3200 s / 330 s |
| AfPO | checks | 9 | 1: 1 a | 76 | 0 | 0 / 0 | 68 s / 9 s |
| AfPO | release | 22 | 6: 4 a, 2 c | 64 | 0 | 0 / 0 | 212 s / 15 s |
| AfPO | release with imports | 20 | 1: 1 a | 74 | 0 | 2 / 2 | 141 s / 5 s |
| AfPO | each target by itself | 45 | 7: 4 a, 3 c | 60 | 2, plugins | 0 / 0 | 2490 s / 256 s |
| COLAO | checks | 6 | 1: 1 c | 134 | 0 | 0 / 0 | 78 s / 2 s |
| COLAO | release | 12 | 3: 2 a, 1 b | 122 | 0 | 0 / 0 | 134 s / 4 s |
| COLAO | release with imports | 15 | 3: 2 a, 1 b | 119 | 0 | 0 / 0 | 673 s / 9 s |
| COLAO | each target by itself | 24 | 8: 5 a, 2 b, 1 c | 114 | 2, plugins | 0 / 0 | 528 s / 146 s |
| gallont | checks | 4 | 5: 1 a, 1 b, 3 f | 70 | 0 | 0 / 0 | 71 s / 2 s |
| gallont | release | 6 | 13: 3 a, 1 b, 7 e, 2 f | 61 | 0 | 0 / 0 | 80 s / 3 s |
| gallont | release with imports | 14 | 22: 4 a, 1 b, 7 e, 10 f | 57 | 0 | 0 / 0 | 142 s / 11 s |
| gallont | each target by itself | 25 | 24: 4 a, 7 e, 13 f | 57 | 2, plugins | 0 / 0 | 5594 s / 239 s |
| XPO | checks | 207 | 22: 2 a, 3 e, 17 f | 362 | 0 | 0 / 0 | 840 s / 214 s |
| XPO | release | 9 | 20: 7 a, 11 e, 2 f | 353 | 0 | 0 / 0 | 2275 s / 233 s |
| XPO | release with imports | 221 | 36: 7 a, 11 e, 18 f | 344 | 0 | 0 / 0 | 1427 s / 388 s |
| PPO | checks | 9 | 2: 2 a | 115 | 0 | 0 / 0 | 80 s / 3 s |
| PPO | release | 17 | 4: 4 a | 107 | 0 | 0 / 0 | 56 s / 5 s |
| PPO | release with imports | 58 | 4: 4 a | 102 | 0 | 0 / 0 | 1971 s / 105 s |
| PPO | each target by itself | 74 | 7: 7 a | 94 | 2, plugins | 0 / 0 | 4237 s / 1612 s |
| RBO | checks | 6 | 4: 1 a, 1 b, 2 g | 164 | 0 | 0 / 0 | 290 s / 40 s |
| RBO | release | 10 | 8: 5 a, 1 b, 2 g | 152 | 0 | 0 / 0 | 252 s / 65 s |
| RBO | `make all` | 12 | 8: 5 a, 1 b, 2 g | 158 | 0 | 0 / 0 | 1853 s / 76 s |
| RBO | release with imports | 10 | 8: 5 a, 1 b, 2 g | 152 | 0 | 0 / 0 | 1861 s / 66 s |
| RBO | each target by itself | 22 | 10: 5 a, 1 b, 2 g, 2 i | 143 | 18 | 0 / 0 | 4951 s / 411 s |
| SLSO | checks | 9 | 3: 1 a, 1 b, 1 g | 155 | 0 | 0 / 0 | 152 s / 10 s |
| SLSO | release | 21 | 7: 4 a, 2 b, 1 g | 137 | 0 | 0 / 0 | 205 s / 17 s |
| SLSO | `make all` | 23 | 7: 6 a, 1 g | 149 | 0 | 0 / 0 | 313 s / 16 s |
| SLSO | release with imports | 22 | 6: 4 a, 1 b, 1 g | 137 | 0 | 0 / 0 | 81 s / 16 s |
| SLSO | each target by itself | 49 | 8: 4 a, 3 b, 1 g | 131 | 2, plugins | 0 / 0 | 979 s / 234 s |
| HsapDv, MmusDv, with one line changed | checks | 8 | 1: 1 g | 116 | 0 | 0 / 0 | 446 s / 4 s |
| HsapDv, MmusDv, with one line changed | release | 66 | 3: 1 a, 2 g | 106 | 2, plugins | 0 / 0 | 1358 s / 11 s |

## Each target by itself

| Repository | Targets run | Succeed on both | Fail on both | Fail with the ODK alone | Fail with owlmake alone | Files not there on either side |
|---|---|---|---|---|---|---|
| COB | 309 | 160 | 146 | `validate_idranges` | `tmp/robot.jar`, `tmp/source-chebi.owl` | 135 |
| OHD | 139 | 134 | 4 | `validate_idranges` | none | 21 |
| AfPO | 82 | 73 | 8 | `validate_idranges` | none | 10 |
| COLAO | 64 | 62 | 2 | none | none | 4 |
| gallont | 78 | 76 | 1 | `validate_idranges` | none | 7 |
| PPO | 114 | 111 | 3 | none | none | 4 |
| RBO | 121 | 93 | 3 | `validate_idranges` | `no-mirror-recreate-components`, `prepare_initial_release`, `prepare_release`, `prepare_release_fast`, `rbo-base.json`, `rbo-base.owl`, `rbo-full.json`, `rbo-full.owl`, `rbo.json`, `rbo.owl`, `recreate-components`, `release_diff`, `reports/rbo-edit.owl-obo-report.tsv`, `reports/rbo.owl-obo-report.tsv`, `reports/release-diff.md`, `reports/validate_profile_owl2dl_rbo.owl.txt`, `robot_reports`, `templates`, `test`, `test_fast`, `tmp/merged-rbo-edit.owl`, `tmp/ontologyterms.txt`, `tmp/pre_seed.txt`, `tmp/seed.txt` | 21 |
| SLSO | 140 | 135 | 4 | `validate_idranges` | none | 30 |

- `validate_idranges` fails with the ODK since its checker, Ammonite, downloads its libraries as it
  starts, and the server refused this machine (HTTP 429). owlmake has the check itself.
- The files not there on either side are release files, which a release moves to the root of the
  repository, where they are compared, and files that both builds take away again, such as the
  lists of terms from which an import is made.
- `om make --list-targets` also prints patterns, such as `subsets/{stem}.owl`. They are no targets, and
  are in no count.

- What a target by itself shows and a release does not: a release takes files that are committed as
  they are, and `recreate-components` makes them again. That is where RBO stops, and where SLSO did.
- COB's targets for ChEBI fail on both sides. `chebi.owl` has 896 MB, and the connection broke each
  time after at most 200 MB. For the last of owlmake's runs the cache said "not found" instead, so
  that they would fail at once.
- A download that fails fails its target with owlmake, and `curl` without `-f` saves the error page
  and goes on. This is meant, and it is why `tmp/source-chebi.owl` and `tmp/robot.jar` of COB fail
  with owlmake alone.

## Why files differ

The letters are those of the table.

- **a. Row order.** `reports/edges.tsv`, `synonyms.tsv`, `xrefs.tsv` and a few others are the
  answers of queries that ask for no order, and ROBOT gives the rows in another order on every
  run. The rows are the same. `tmp/pre_seed.txt.tmp` is such a file, before it is sorted.
- **b. Which label is shown.** Some terms have two or more labels. ROBOT shows one of them in a
  comment or in a report, and which one is chance: two runs of `make` give two answers for the
  reports of RBO, and of 9 runs of ROBOT for `slso.obo` 6 gave owlmake's bytes and 3 make's.
- **c. Chance in a file of ROBOT's.** ROBOT gives several results for one input, and owlmake's
  is one of them. Shown by running ROBOT again: `afpo.obo` 6 times, 5 with owlmake's bytes;
  `afpo-full.obo` 9 times, 1 with owlmake's bytes; `afpo-base.obo` and `afpo-simple.obo` 9 times each,
  7 and 2 with owlmake's bytes; COLAO's `tmp/colao-preprocess.owl` 9 times,
  4 results, 2 with owlmake's bytes.
- **d. `is_obsolete:` lines in OBO files.** owlmake writes the notes on such a line in
  alphabetical order, and ROBOT in another that is the same on every run (18 of 18). This is
  owlmake's fault (#1309). Nothing is lost.
- **e. ROBOT 1.9.5** (#1308). In a build that follows ODK 1.5.0, owlmake writes as ROBOT 1.9.6 does:
  other prefixes in OBO files, other contents of the JSON files, and the statements that ROBOT 1.9.5
  loses: 7 in the base file of gallont, and 10 in `xpo.owl` and `xpo-full.owl` each. Those 10 are
  parents of two classes that are said to be equal: ROBOT 1.9.5 makes each of the two a parent of
  the other, and then drops every other parent of both. That was seen in three runs of it, and not
  in ROBOT 1.9.6 and 1.9.7.
- **f. The version of the OWL API** in the last line of each OWL file, for ODK 1.5.0 (#1255).
  Nothing else differs in the files counted here.
- **g. Two checks of the report.** ROBOT 1.9.6 and 1.9.7 leave out which synonym two terms share,
  and ROBOT 1.9.5 to 1.9.7 report the definitions of obsolete terms too (#1255). The rows are
  warnings and notes, no errors, and every other row is the same but for b.
- **h. A statement ROBOT loses.** COB's `tmp/relaxed-bco.owl` is made from BCO, which says that one
  property is the same as another one read backwards. ROBOT 1.9.6 writes nothing of that (three runs,
  the same bytes), and owlmake writes it. Seen only among the targets by themselves; the pull request
  #1286 deals with it.
- **i. What stops RBO** (#1307), as its part below says. The files made from its templates are not made again
  there, so what is made of those has other contents.

The pull request #1286, which is not merged, deals with g as well.

## Repository by repository

### COB (`OBOFoundry/COB` at `34302c1a`, ODK 1.5.2)

It can switch. Every line of its two workflows ends as with the ODK, and the only files that
differ are two tables whose rows ROBOT writes in another order each time. `cob_test` fails on
both sides: it needs a file that `COB_TO_EXTERNAL` is to name, and nothing in the repository
gives that variable a value. `refresh-imports` has nothing to do in either build, and
`recreate-components`, which a workflow asks for, is a target of neither.

Its `owlmake.yaml` states the whole build (1,041 lines), since its ODK configuration names a
release file, `cob-root`, that no standard build has.

### OHD (`oral-health-and-disease-ontologies/ohd-ontology` at `d2c47deb`, ODK 1.5.2)

It can switch. Three OBO files of a release differ in the order of the notes on three
`is_obsolete:` lines each. The repository's `Makefile` is of ODK 1.5.2 and its workflow names the
image of 1.5; 1.5.2 was used here. The workflow gives ROBOT 32 GB of memory, which this machine
has not; 6 GB were enough.

The file states the whole build (1,225 lines), since the committed `Makefile` is not the one ODK
1.5.2 generates for the configuration.

### AfPO (`h3abionet/afpo` at `bb917a2c`, ODK 1.5.1)

It can switch. Every file that differs is one ROBOT writes differently by itself. A release that
downloads its imports again fails on both sides, with the same two errors in the report: the
import of OMO that is published today gives one property two labels. Files made before that point
are the same.

### COLAO (`insect-morphology/colao` at `4bb46b95`, ODK 1.5.1)

It can switch. Every file that differs is one ROBOT writes differently by itself.

### gallont (`adeans/gallont` at `50a3bc30`, ODK 1.5)

Every build and check passes from the file alone, which is 20 lines. The `.obo`, `.json` and base
files of a release have other bytes than ODK 1.5 writes (e), so the first release made with owlmake
would show those changes once. A move to ODK 1.5.1 or later would show the same ones. If the owners
accept that, it can switch.

### PPO (`PlantPhenoOntology/PPO` at `a30510cc`, ODK 1.5.4)

It can switch. Every file that differs is a table whose rows come in another order each time.

### RBO (`Radiobiology-Informatics-Consortium/RBO` at `131f012c`, ODK 1.5.4)

It cannot switch yet, though its checks, its release and `make all` pass and all release files have
the same bytes. (The two reports differ in the rows of two checks, g, none of them an error.) The
release takes the ontology files made from the templates as they are committed. The first edit of
`src/templates/RBO_classes.tsv` has its file made again, and there owlmake stops: `TYPE: MANCHESTER
PARSE ERROR the expression () cannot be parsed`, for lines 364 and 409.

ROBOT builds that table by mistake. The two terms, "radon dosimeter" and "mass number", have no type
in their rows, and line 283 is a class without a label. ROBOT takes the empty label for a name, so
the empty type of the two rows means that class to it, and it writes that a radon dosimeter and a
mass number are of the class "planned irradiation". The release of RBO says so today. This is the
fault of a tool that owlmake is to copy in a build that follows its release (#1307).

Nothing else stops it. An owlmake that differs only in that one line of code, and is not on any
branch, was run over the same 121 targets: 117 succeed as with the ODK, 3 fail as with the ODK, none
fails with owlmake alone, and the file of `RBO_classes.tsv` has the bytes ROBOT writes. Without that
line, 24 of the 121 fail with owlmake alone. The 18 files that only `make` wrote there are what is
made behind that stop, the two plugins, and an error page that was saved as `tmp/chebi-download.owl`.

### SLSO (`nasa/LSDAO` at `830c437c`, ODK 1.5.4)

It cannot switch with dev as it is, and it can with the two fixes that were measured. Two things stop it:

- Its catalog says that the Dublin Core terms are to be read from another address of the web, and
  owlmake takes that address for a file and stops every build (#1266). With the fix it reads the
  address, as ROBOT does.
- Two of its templates, `slso_classes.tsv` and `slso_environments.tsv`, have a letter that is not
  UTF-8, such as the "á" of "Kármán" in line 51 of the first. owlmake refuses such a file. A release
  passes all the same, since it takes the files made from the templates as they are committed; the
  next edit of a template stops it. With the fix owlmake reads the letter as `�`, as ROBOT does, and
  says which line it is in.

The draft pull request #1286 has both, in more places, and a measurement of this repository of its own.
By that measurement SLSO can switch once it is merged.

In `slso.obo` and `slso-full.obo` the comments at the end of some lines show another of the two labels
of `BFO:0000054` (b).

### HsapDv and MmusDv (`obophenotype/developmental-stage-ontologies` at `833c68f8`, ODK 1.5.4)

They cannot switch today. Both come from one repository, and `om make --regenerate` writes no file
for it: `life-stages.Makefile` makes a list of names lower case with the command `tr`, and owlmake
does not run a command while it writes the file (#1128).

That is the only line in the way. In a copy where the names stand in lower case, owlmake wrote the
file (120 lines), and the checks and the release passed from it alone. Of the files of the release,
66 have the same bytes, and the 3 others are a table (a) and the report (g). `make` also wrote the
two plugins of ROBOT, `kgcl.jar` and `sssom.jar`, whose commands owlmake has itself.

### HANCESTRO (`EBISPOT/hancestro` at `21cab556`)

It is no longer on ODK 1.5: since 24 December its `Makefile` and its workflow are of ODK 1.6.1. That
commit is in `small-odk.md`, where no difference is owlmake's.

### XPO (`obophenotype/xenopus-phenotype-ontology` at `16a2dc1a`, ODK 1.5)

Its checks, its release and its release with imports pass from the file alone. Of the 12 release
files none has the bytes ODK 1.5 writes, all because of e and f. To see that nothing else is behind
it, the release was built once more with `make` in the image of ODK 1.5.2, which has ROBOT 1.9.6: all
12 release files then have the same bytes as owlmake's.

So the first release made with owlmake shows the changes that a move to ODK 1.5.2 would show, and
some of them are gains: `xpo.owl` says again that a protein is an information biomacromolecule. If the
owners accept that, it can switch.

ROBOT needs up to 6.5 GB of memory for the release with imports, and owlmake 4.2 GB. The targets were
not built each by itself: there are 307, and the ODK could not have done them all on the same day.

## What was not measured

- XPO's targets each by itself, as its part says, and those of HsapDv and MmusDv, whose build is a
  changed copy.
- Lines that publish something: `public_release`, `update_docs`, and the parts of the workflows that
  push or upload.
- COB's targets for ChEBI, since the file could not be downloaded.
- The binary measured holds dev as it was at `c1ccaf68`. With dev at `db3e03f7` and the two fixes the
  ten `owlmake.yaml` files come out with the same bytes, but nothing was built again.
