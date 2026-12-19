# chebi_obo_slim against ODK v1.6.1 (issue #172, part 1)

Measured 2026-12-19.

**Result.** From `owlmake.yaml` alone, with the `Makefile` and `odk.sh` moved out of the
tree, `om make all` writes every file `make all` writes. Three are byte-identical to
ODK's. The fourth, `chebi_slim.obo`, is byte-identical to one of the two files ODK
itself writes for this input, and differs from the other by one pair of lines that
ROBOT orders at random. `make all MIR=false` (the README's other line), `clean` and the
bare default goal match too.

Two owlmake defects found on the way are fixed on this branch, each with a test that
fails without its fix; the build was measured again after them. Three points need a
decision of the owner's ([below](#decisions-for-the-owner)).

## What was measured

| | |
|---|---|
| Repository | `obophenotype/chebi_obo_slim` at `6c01778` (head of `main`). The issue looked at `c043814`; the two differ only in `seed.txt` (+22 lines) and the committed `chebi_slim.obo` |
| Reference | `obolibrary/odkfull:v1.6.1`, the image the repository's CI and `odk.sh` name: GNU Make 4.3, ROBOT 1.9.10, OWL API 4.5.29 |
| owlmake, first measurement | dev `3de70e6` (`om 0.5.0`), `cargo build --profile fast`, sha256 `4bae0177b8416ea2fbdd1895ebfe4f933f63434f832e1ab28792c248b52d98ee` |
| owlmake, after the fixes | this branch at `46b5eda`, same profile, sha256 `fb2699ebf7af4c286c03f5e00f5085301157dd0f4fba9792ff381e8ccc14156f`. Before measuring with it, both fixes were shown at work in it (the new fixture passes; the failure report below appears) |
| Input | `chebi.owl.gz` 67,936,036 bytes, sha256 `b0979ea3acc4639f223de4b361ef8194625358b023ac0d54a2d82fa77e13620c` (CHEBI of 17 Dec 2026). Every MIR=true build downloaded these same bytes; every MIR=false build was given this file |

Each binary was copied out of `target/` before its first run and not rebuilt while it
was in use. Every build ran in its own fresh clone at `6c01778`.

### Commands

Reference, as the repository's CI runs it (`odk.sh`'s memory settings; `--network host`
so the recipe's `curl` reaches the PURL):

```sh
docker run --rm --network host -e ROBOT_JAVA_ARGS=-Xmx6G -e JAVA_OPTS=-Xmx6G \
  -v "$TREE":/work -w /work obolibrary/odkfull:v1.6.1 /usr/bin/time -v make all
# run 2, in another clone with chebi.owl.gz placed in mirror/:   … make all MIR=false
# and: make clean · make MIR=false · make -n public_release GHVERSION=v2026-12-19 · make -n all MIR=false IMP=false
```

owlmake, at the repository root:

```sh
om make --plan-only --regenerate
mv Makefile odk.sh ../moved-out/
om make all
# and, each in a fresh clone: om make all MIR=false · om make clean · om make MIR=false · om make all MIR=false IMP=false
```

### Surface

`om make --list-targets` prints 7 targets, the same 7 that GNU Make's database lists for
the Makefile under `MIR=true`: `all`, `chebi_slim.obo`, `chebi_slim.owl`, `clean`,
`mirror/chebi.owl`, `mirror/chebi.owl.gz`, `public_release`. Its 4 files
(`--list-files`) are all made by `all`. Two clones gave a byte-identical plan.

## Results, target by target

Every file was rebuilt on both sides: each file's mtime is later than its own tree's
checkout instant (`harness/compare.sh`). No file is carried and none matches
vacuously. No file is missing on either side.

### `all` — the four files (MIR=true, as CI runs it)

| File | ODK | owlmake | Verdict |
|---|---:|---:|---|
| `chebi_slim.owl` | 137,118,428 | 137,118,428 | identical |
| `chebi_slim.obo` | 40,679,466 | 40,679,466 | identical to ODK run 2; differs from ODK run 1 at byte 16,961,805 (line 313,387) |
| `mirror/chebi.owl` | 896,203,709 | 896,203,709 | identical |
| `mirror/chebi.owl.gz` | 67,936,036 | 67,936,036 | identical (each side's own download) |

The same four results came from the first measurement (dev `3de70e6`) and from the build
after the fixes (`46b5eda`): all four sha256 sums are equal (`logs/sha256-*.txt`).

- ODK run 1: exit 0 in 388 s (about 94 s of it the download), peak 6,559,524 KiB.
- owlmake on dev: exit 0 in 362.0 s (133 s download), peak 8,925 MiB.
- owlmake after the fixes: exit 0 in 286.3 s (75 s download), peak 8,913 MiB.

The first attempt of three of those builds was cut off by this sandbox's network
(curl error 18 after 95 s; owlmake after 21 s and 76 s). In each case the next attempt
succeeded. Neither side retries a body cut off part-way: `curl --retry` does not count
error 18 as transient, and owlmake retries only a failed connection or a 5xx answer.

### `all` with `MIR=false`

ODK run 2 against owlmake, each given the same `chebi.owl.gz`: **4 of 4 identical**, on
dev and after the fixes (`logs/compare-*MIRfalse*`). ODK took 292.9 s (peak
6,795,684 KiB); owlmake took 249.5 s on dev and 230.3 s after the fixes (peak about
8,910 MiB). Other jobs ran beside some of these builds, so the times are indicative.

### The bare default goal, `MIR=false`

With `mirror/chebi.owl` removed, `make MIR=false` and `om make MIR=false` each build
only `mirror/chebi.owl` (the `.gz` is pinned), and the two are identical.

### `clean`

Both sides remove exactly `mirror/chebi.owl` and `mirror/chebi.owl.gz`, on dev and after
the fixes (`logs/*tree-*-clean.txt`). owlmake also leaves its own work directory; see
the decisions below.

### `public_release` — planned, not run

It needs `gh`, a login and a GitHub release, so it was not run. Its plan has 4 steps, and
they are the 4 commands `make -n public_release GHVERSION=v2026-12-19` prints:
`test v2026-12-19`, `ls -alt chebi_slim.owl chebi_slim.obo`, `gh auth login`,
`gh release create v2026-12-19 --title "2026-12-19" --draft chebi_slim.owl chebi_slim.obo --generate-notes`.
`GHVERSION` is a declared parameter, and `gh` is listed under `requires`.

## Why `chebi_slim.obo` differs from ODK run 1

At byte 16,961,805, in CHEBI:33699 (messenger RNA):

```
ODK run 1                              owlmake, ODK run 2
synonym: "mRNA" RELATED [iupac]        synonym: "mRNA" RELATED [uniprot_ft]
synonym: "mRNA" RELATED [uniprot_ft]   synonym: "mRNA" RELATED [iupac]
```

ROBOT 1.9.10 puts these two lines in a random order on each run:

- OWL API's OBO writer sorts a frame's clauses with `ClauseComparator`, which compares
  only a clause's value and second value (for a synonym, its text and its scope). The
  xrefs never enter the comparison, so two synonyms with the same text and scope stay
  in the order the translator produced them.
- `OWLAPIOwl2Obo` walks `ontology.getAnnotationAssertionAxioms(iri)`. In OWL API 4.5.29
  that is `MapPointer.getValues` (an `ArrayList` copied from the subject's collection)
  passed through `asSet`, which adds each element to a new `java.util.HashSet` in turn.
  That set iterates by bucket, and two axioms in one bucket come out in the order they
  were added.
- A subject with four or more annotation assertions keeps them in an `HPPCSet` (hppcrt
  `ObjectHashSet`). Its iteration order is perturbed by a per-instance seed,
  `MurmurHash3.mix64(System.nanoTime() ^ System.identityHashCode(new Object()))`
  (unless `-Dtests.seed` is set).
- CHEBI:33699 has 10 annotation assertions, so the table has 16 buckets. The two
  synonyms hash to −962,595,758 (`uniprot_ft`) and −1,127,222,190 (`iupac`), and both
  land in **bucket 13**. Their order is therefore the HPPC order, which is random.
  CHEBI:33697's `"RNA"` pair sits in buckets 6 and 22 of 32, which is why that pair is
  stable on every side.

This was measured, not inferred (`harness/Probe.java`, `logs/owlapi-probe.log`). Three
loads of the identical `chebi_slim.owl` in one JVM gave the pair as uniprot_ft/iupac,
then iupac/uniprot_ft, then uniprot_ft/iupac. Every sample below comes from identical
input:

| Run | Order |
|---|---|
| ODK `make all` (run 1) | iupac, uniprot_ft |
| ODK `make all MIR=false` (run 2) | uniprot_ft, iupac (file byte-identical to owlmake's) |
| `robot convert` of the identical `chebi_slim.owl` to OBO | uniprot_ft, iupac (byte-identical to owlmake's) |
| ODK's committed release of 2026-12-14 (older CHEBI) | uniprot_ft, iupac |
| owlmake (every run) | uniprot_ft, iupac |

owlmake puts the pair in the same bucket (13) and breaks the tie deterministically, by
each axiom's bucket in the set of every annotation assertion of the document
(`aa_set_key`). So it writes one of the two files ROBOT writes for this input. Nothing
in owlmake is wrong here, but a comparison of this file needs more than one reference
run.

## The 851 KB gap the issue saw

The issue's run used om 0.4.27, built from `c02fc46`, on `c043814` and an older CHEBI.
It wrote 39,776,415 bytes against ODK's 40,627,747. To find out why, I rebuilt
`c02fc46` (sha256 `e62dfc5c…1964f`). On `6c01778` it regenerates exactly the 175-line
plan the issue recorded, byte for byte. On today's input (`all MIR=false`) it writes
**39,827,253 bytes** against ODK's 40,679,466: the same gap, now 852,213 bytes. Its
`chebi_slim.owl` is identical to ODK's.

The whole difference is how the chemrof properties are spelled, on 133,293
`property_value:` lines, plus 4 header lines:

- 0.4.27 declared the source document's prefixes as `idspace:` lines (`chemrof`,
  `foaf`, `oboInOwl`, `terms`) and shortened with them: `chemrof:charge`,
  `chemrof:inchi_string`.
- ROBOT writes no idspaces for this document. It spells an IRI by OWL API's identifier
  rule: a local name with exactly one `_` becomes `inchi:string`, `monoisotopic:mass`,
  `smiles:string`; any other local name is written as the full IRI,
  `https://w3id.org/chemrof/charge`. The clauses are then sorted by that spelling.

Proof: `harness/rewrite_chemrof.py` rewrites 0.4.27's file by that rule, drops the
`idspace:` lines and re-sorts the `property_value:` runs. Its output is byte-identical
to ODK's file. Commit 68092d0 (on dev, not in `c02fc46`) made the change: "a prefix the
document declares is written for a new-format document only".

## The issue's other points

- **The rule that makes two files at once (`a b &: …`)**: fixed on dev. The plan has no
  `&` target, `chebi_slim.obo` is `made_by: chebi_slim.owl`, and the recipe ran once.
- **`public_release` losing its `ls -alt` line**: fixed on dev (see above).
- **`.owlmake-odk-tmp/` left in the repository**: still true; see decision 1.
- **`ontology_iri` and `reasoner: ELK` in the plan**: still true; see decision 2.

## Defects found and fixed on this branch

### 1. `IMP=false` pinned a target the Makefile never gates on `IMP` (2c965b0)

With `seed.txt` newer than the outputs:

- `make -n all MIR=false IMP=false` runs the extract recipe.
- dev's `om make all MIR=false IMP=false` printed ``make: `chebi_slim.owl` pinned (IMP=false)``
  and `[PASS] chebi_slim.owl`, built nothing and exited 0.

Ingest had put every target made from a file in `mirror/` into the `imports` group, and
every target named like a pattern into `patterns`, whatever the configuration read.

This is the class of #117 (`MIR`) and #170 (`PAT`), and one change covers what the three
have in common: **a switch the build configuration never reads pins nothing.**

- *Ingest*: a recipe target joins `imports` or `patterns` only when the configuration
  reads `IMP` or `PAT` (`MakeModel::reads_variable`: a conditional consults it, or a
  rule, recipe line or assignment that was read expands it).
- *Run*: `IMP=`, `MIR=` and `PAT=` steer the run only where the plan has the switch: a
  conditional of its configuration consults it (`gating_flags`), or a target of its own
  exists only under it. Anywhere else the assignment reaches the steps' environment, as
  every assignment does, and pins nothing.

Test: the plan-time fixture `switches-the-build-never-reads`, recorded with GNU Make
4.3. Its Makefile reads none of the three switches and holds a target made from a
mirror, an import whose mirror is a recipe of its own, and a target named like a
pattern product. It is built from the plan alone under `IMP=false MIR=false PAT=false`.
GNU Make builds all five files.

- Before the fix, the build stopped with "`out.txt` is pinned by IMP=false but is not
  present". With that fixed alone, it stopped on the mirror ("pinned by MIR=false").
- After the fix, all five files match GNU Make's.

How far it reaches into the two issues:

- **#117**: its reproduction (`om make MIR=false mirror/x.owl` after editing `x.ttl`)
  now rebuilds `tmp/x.ttl` and the mirror with the new label. #117's second half is not
  fixed: a current mirror is still reported `pinned (MIR=false)` when no switch was
  given.
- **#170**: `PAT=false` pinned no recipe target before or after; `patterns` membership
  only added `when: [patterns]` to the plan. The change removes that membership where
  `PAT` is not read. #170's main case is unchanged: membership by name in
  configurations that do read `PAT` (MONDO, ECTO, CL, OBA).

Re-measured: chebi's regenerated plan loses exactly its two `when: [imports]` lines
(`logs/plan-diff-before-after-fix.txt`). `om make all MIR=false IMP=false` with
`seed.txt` newer now rebuilds `chebi_slim.owl` and `.obo`, as make does, and both are
byte-identical to ODK run 2 (`logs/om-fixed-imp-false.log`). The four files of `all`
are unchanged, under both values of `MIR`.

### 2. A target that failed was reported `[PASS]` when another path reached it (46b5eda)

On dev, with the download cut off, the log read `make: [FAIL] chebi_slim.owl: …` and
then `[PASS] chebi_slim.owl`. `chebi_slim.obo`, made by the recipe of `chebi_slim.owl`,
reached the failed target again and counted as made.

The cause: a recipe target's claim was marked built *before* its steps ran (so that no
later path would build it again), and the mark stayed when the steps failed. Now a claim
answers `Claimed::Failed` for a target recorded in `Repo::failed`. Every path that
claims a target fails with "`X` failed earlier in this run". Recipe and step targets
record their own failure, as release artefacts already did. A failed target is still
never built twice in a run.

Test: `tests/recipe.rs::a_target_that_failed_is_reported_failed_wherever_it_is_reached_again`,
chebi's shape in small. Without the fix it fails on `[PASS] broken.txt`.

Re-measured on a real cut-off download (`logs/om-fixed-all-MIRtrue.attempt1.log`):

```
make: [FAIL] chebi_slim.owl: running target `mirror/chebi.owl.gz`: … response body closed before all bytes were read
[FAIL] chebi_slim.owl: `chebi_slim.owl` failed earlier in this run
make: [FAIL] chebi_slim.obo: `chebi_slim.obo`: 1 of 1 check(s) failed: chebi_slim.owl
Error: 2 target(s) failed: chebi_slim.owl, chebi_slim.obo
```

Tests run for these changes: `plan_time` (9), `plan_only` (46), `builtin_rules` (28),
`recipe` (46), and the library tests of `odk::planner`, `odk::makefile`, `cmd::make`
and `build::`. All pass.

## Decisions for the owner

1. **Whether `.owlmake-odk-tmp/` should outlive the build, and `clean`.** After
   `om make all` it holds 583 MB: `chebi.owl.ofn` (473,416,423 bytes, a cache of
   `mirror/chebi.owl`), `chebi_slim.owl.ofn` (137,118,428 bytes), two `.omcache`
   companions, and a `.gitignore` of `*`. That `.gitignore` keeps it out of `git status`
   and out of CI's auto-commit. It survives `clean`. ODK leaves nothing.

   - `clean` runs exactly the repository's recorded steps, which is right: the plan is
     the contract, and `tests/plan_time.rs` already excludes the work directory from the
     files a build must leave.
   - But `resolve_input` reads `.owlmake-odk-tmp/<name>.ofn` precisely when the real
     file is *absent*. After `clean`, or after any deletion, a later step that does not
     rebuild its input first would read the cache of a deleted file. That is CLAUDE.md's
     "what operation makes it a lie, and does the carrier know". In chebi every path
     rebuilds `mirror/chebi.owl` before reading it, and I found no reachable wrong
     output.
   - In this build the caches are never read, because both inputs exist as real files.
     They cost 29–31 s of writing per build.

   The options all change behaviour somewhere:
   - (a) delete the work directory when a build ends;
   - (b) use a cache only for a file built in the same run;
   - (c) let `clean` remove the caches of what it deletes, which adds to a recorded target.

   (a) and (b) change which bytes an `--output-dir` build reads across runs (MONDO
   depends on how an input is re-read). So this is left for a decision.
2. **`ontology_iri` and `reasoner` in a `use_builtin_rules: false` file.** Both are
   required: with either removed the file is refused ("must state `ontology_iri`: there
   is no standard build to derive it from"). Nothing this build runs reads either one.
   `Plan::reasoner` is read only by the `--plan-only` banner, and `Plan::ontology_iri`
   only by the merged-import code. Ingest fills them with `$(ONTBASE).owl`, a value this
   Makefile never forms, and ELK. For a configuration with no `ONTBASE` it writes
   `http://purl.obolibrary.org/obo/.owl`. That conflicts with "nothing in a plan should
   be inert" and with the file holding only what the repository decided. Making them
   optional changes the contract of every repo-own file, so it is left for a decision.
3. **What fix 1 means beyond chebi.** In a repository whose build configuration never
   reads `IMP`, `MIR` or `PAT`, those assignments now change nothing, including for the
   import products and mirrors owlmake builds with its own engines. That is what make
   does with such a configuration. EFO (hand-written Makefile) is the likeliest
   repository affected, and it has not been re-measured.

## What could not be run

- `public_release`: it needs `gh`, a login and a release on the repository, so it was
  planned and compared with `make -n` only, as instructed.
- A bare `make` under MIR=true: it runs only `clean` and the download; not run on this
  network.
- Other repositories (PRO slim, OBA, EFO) were not built with the fixes.

## Files here

- `chebi_obo_slim/owlmake.yaml`: the plan this branch writes at `6c01778`.
  `logs/plan-diff-before-after-fix.txt` shows how it differs from dev's.
- `chebi_obo_slim/logs/`:
  - every build's log (curl and progress lines removed);
  - sha256 lists and per-file comparisons;
  - the `chebi_slim.obo` diff and the OWL API probe output;
  - tree listings around `clean`;
  - the `IMP=false`, failure-report and `public_release` evidence.
- `chebi_obo_slim/harness/`:
  - `tm`: wall time and peak RSS;
  - `compare.sh`: per-file comparison, each side's file timed against its own checkout;
  - `Probe.java`: OWL API iteration order and buckets;
  - `rewrite_chemrof.py`: the 0.4.27 spelling check.
