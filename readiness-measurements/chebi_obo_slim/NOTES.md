# chebi_obo_slim against ODK v1.6.1 (issue #172, part 1)

Measured 2026-12-19. All four output files of `make all` come out of `om make all`,
built from `owlmake.yaml` alone. Three are byte-identical to ODK's. The fourth,
`chebi_slim.obo`, differs from the first ODK run by one pair of lines that ROBOT
itself orders at random. A second ODK run on the same input wrote owlmake's bytes
exactly.

## Set-up

| | |
|---|---|
| Repository | `obophenotype/chebi_obo_slim` at `6c01778` (head of `main`; the issue looked at `c043814`, which differs only in `seed.txt` (+22 lines) and the committed `chebi_slim.obo`) |
| Reference | `obolibrary/odkfull:v1.6.1` (GNU Make 4.3, ROBOT 1.9.10, OWL API 4.5.29), run as `odk.sh` runs it (`ROBOT_JAVA_ARGS=-Xmx6G JAVA_OPTS=-Xmx6G`), plus `--network host` so its `curl` can reach the PURL |
| owlmake | `om 0.5.0`, dev `3de70e6`, `cargo build --profile fast`, sha256 `4bae0177b8416ea2fbdd1895ebfe4f933f63434f832e1ab28792c248b52d98ee`; copied out of `target/` before the first run and not rebuilt during the measurement |
| Input | `chebi.owl.gz` 67,936,036 bytes, sha256 `b0979ea3acc4639f223de4b361ef8194625358b023ac0d54a2d82fa77e13620c` (CHEBI of 17 Dec 2026). Both MIR=true builds downloaded it themselves and got these bytes; the MIR=false builds were given this file |
| Procedure | Two fresh clones at `6c01778`. Reference: `make all`. owlmake: `om make --plan-only --regenerate` at the root (the 73-line `owlmake.yaml` here), `Makefile` and `odk.sh` moved out of the tree, then `om make all` |

Surface: `om make --list-targets` prints 7 targets, the same 7 that GNU Make's database
lists for the Makefile under `MIR=true`: `all`, `chebi_slim.obo`, `chebi_slim.owl`,
`clean`, `mirror/chebi.owl`, `mirror/chebi.owl.gz`, `public_release`. Its 4 files
(`--list-files`) are all built by `all`. `clean` was run separately. `public_release` was
planned but not run, as asked.

## Results

### `make all` / `om make all` (MIR=true, as CI runs it)

Each file's mtime was checked against its own tree's checkout instant: every file was
rebuilt on both sides, so no file matches vacuously.

| File | ODK | owlmake | |
|---|---:|---:|---|
| `chebi_slim.owl` | 137,118,428 | 137,118,428 | identical |
| `chebi_slim.obo` | 40,679,466 | 40,679,466 | **one pair of lines swapped** (below) |
| `mirror/chebi.owl` | 896,203,709 | 896,203,709 | identical |
| `mirror/chebi.owl.gz` | 67,936,036 | 67,936,036 | identical (each side's download) |

Exit 0 on both sides. ODK took 388 s (6:27.95, of which about 94 s was the download)
with a peak of 6,559,524 KiB. owlmake took 362.0 s (133 s download) with a peak of
8,925 MiB. The recipe ran once: the log shows `chebi_slim.owl` built and nothing for
`chebi_slim.obo`.

The first attempt at each build failed on this sandbox's network: `curl: (18)
transfer closed with 36363488 bytes remaining` after 95 s, and owlmake's `response
body closed before all bytes were read` after 21 s. Each succeeded on the next try.
Neither retries a body cut off part-way: `curl --retry` does not count error 18 as
transient, and owlmake retries only a failed connection or a 5xx. Logs:
`logs/*attempt1.log`.

### `make all MIR=false` / `om make all MIR=false` (the README's other line)

Two more fresh clones were given the same `chebi.owl.gz`, and owlmake's plan was
regenerated in the second. That plan is byte-identical to the first.
**4 of 4 identical** (`logs/compare-MIRfalse.txt`). ODK took 292.9 s with a peak of
6,795,684 KiB; owlmake took 249.5 s with a peak of 8,915 MiB. Both runs had other
jobs beside them (the OWL API probe and a cargo build respectively), so the times are
indicative only.

### Bare `make MIR=false` / `om make MIR=false` (default goal)

With `mirror/chebi.owl` removed, both sides built only `mirror/chebi.owl` (the
`.gz` was pinned), and the two are identical.

### `clean`

Both sides removed exactly `mirror/chebi.owl` and `mirror/chebi.owl.gz`
(`logs/*-tree-*-clean.txt`).

## Why `chebi_slim.obo` differs

The only difference is in CHEBI:33699 (messenger RNA), lines 313,387–313,388:

```
ODK run 1                              owlmake, and ODK run 2
synonym: "mRNA" RELATED [iupac]        synonym: "mRNA" RELATED [uniprot_ft]
synonym: "mRNA" RELATED [uniprot_ft]   synonym: "mRNA" RELATED [iupac]
```

ROBOT 1.9.10 puts these two lines in a random order on each run:

- OWL API's OBO writer sorts a frame's clauses with `ClauseComparator`, which compares
  only the clause's value and second value (for a synonym, its text and its scope).
  The xrefs never enter the comparison, so two synonyms with the same text and scope
  stay in the order the translator produced them.
- `OWLAPIOwl2Obo` walks `ontology.getAnnotationAssertionAxioms(iri)`. In OWL API 4.5.29
  that is `MapPointer.getValues`, an `ArrayList` copied from the subject's collection,
  passed through `asSet`, which adds each element to a new `java.util.HashSet` in
  turn. That set iterates by bucket, and two axioms in one bucket come out in the order
  they were added.
- A subject with four or more annotation assertions keeps them in an `HPPCSet`
  (hppcrt `ObjectHashSet`). Its iteration order is perturbed by a per-instance seed,
  `MurmurHash3.mix64(System.nanoTime() ^ System.identityHashCode(new Object()))`
  (unless `-Dtests.seed` is set).
- CHEBI:33699 has 10 annotation assertions, so the table has 16 buckets. The two
  synonyms hash to −962,595,758 (`uniprot_ft`) and −1,127,222,190 (`iupac`), and
  **both land in bucket 13**. Their order is therefore the HPPC order, which is random.
  CHEBI:33697's `"RNA"` pair sits in buckets 6 and 22 of 32, which is why that pair is
  stable on every side.

Measured, not inferred (`harness/Probe.java`, `logs/owlapi-probe.log`): three loads of
the identical `chebi_slim.owl` in one JVM gave the pair in the order uniprot_ft/iupac,
then iupac/uniprot_ft, then uniprot_ft/iupac. Samples of the end result, all from
identical input:

| Run | Order |
|---|---|
| ODK `make all` (run 1) | iupac, uniprot_ft |
| ODK `make all MIR=false` (run 2) | uniprot_ft, iupac (**file byte-identical to owlmake's**) |
| `robot convert` of the identical `chebi_slim.owl` to OBO | uniprot_ft, iupac (**byte-identical to owlmake's**) |
| ODK's committed release of 2026-12-14 (older CHEBI) | uniprot_ft, iupac |
| owlmake (every run) | uniprot_ft, iupac |

owlmake computes the same bucket (13) and breaks the tie deterministically by the
axiom's bucket in the set of every annotation assertion of the document
(`aa_set_key`). It therefore writes one of the two files ROBOT writes for this input.
A single ODK run may write either order. That is not a defect to fix, but it means a
comparison of this file needs more than one reference run.

### The 851 KB gap the issue saw

The issue's run (om 0.4.27 built from `c02fc46`, on `c043814` and an older CHEBI) wrote
39,776,415 bytes against ODK's 40,627,747. To see why, I built `c02fc46` again
(sha256 `e62dfc5c…1964f`). On `6c01778` it regenerates exactly the 175-line plan the
issue recorded (byte-identical). Run on today's input (`all MIR=false`), it writes
**39,827,253 bytes** against 40,679,466: the same gap, 852,213 bytes. Its
`chebi_slim.owl` is identical to ODK's.

The whole difference is how chemrof properties are spelled in `property_value:` lines
(133,293 lines), plus 4 header lines:

- 0.4.27 declared the source document's prefixes as `idspace:` lines (`chemrof`,
  `foaf`, `oboInOwl`, `terms`) and shortened with them: `chemrof:charge`,
  `chemrof:inchi_string`.
- ROBOT writes no idspaces for this document. It spells an IRI by OWL API's identifier
  rule: a local name with exactly one `_` becomes `inchi:string`, `monoisotopic:mass`,
  `smiles:string`; anything else is the full IRI, `https://w3id.org/chemrof/charge`.
  The clauses then sort by that spelling.

Proof: `harness/rewrite_chemrof.py` rewrites 0.4.27's file by that rule, drops the
`idspace:` lines and re-sorts the `property_value:` runs. Its output is
**byte-identical** to ODK's file. Commit 68092d0 (on dev, not in `c02fc46`) records the
change: "a prefix the document declares is written for a new-format document only".

## The issue's other points

- **The rule that makes two files (`&:`)**: fixed. No `&` target. `chebi_slim.obo` is
  `made_by: chebi_slim.owl` and needs it, and the recipe ran once.
- **`public_release` losing `ls -alt`**: fixed. The plan has 4 steps, and they are the
  4 commands `make -n public_release GHVERSION=v2026-12-19` prints in ODK:
  `test v2026-12-19`, `ls -alt chebi_slim.owl chebi_slim.obo`, `gh auth login`,
  `gh release create v2026-12-19 --title "2026-12-19" --draft chebi_slim.owl chebi_slim.obo --generate-notes`.
  `GHVERSION` is a declared parameter, and `gh` is listed under `requires`. Not run.
- **`.owlmake-odk-tmp/` left in the repository**: still holds. After `om make all` it
  holds **583 MB**: `chebi.owl.ofn` (473,416,423 bytes, a cache of the mirror),
  `chebi_slim.owl.ofn` (137,118,428 bytes), two `.omcache` companions, and a
  `.gitignore` of `*`. That `.gitignore` keeps it out of `git status` and so out of
  CI's auto-commit (`file_pattern: .`). It survives `clean`, which removes the mirror
  it caches. ODK leaves nothing. (68092d0 removes the directory only when it is empty.)
- **`ontology_iri` and `reasoner: ELK` in the plan**: still holds, and the cause is now
  known. Both are required in a `use_builtin_rules: false` file. With either line
  removed the file is refused: "a build of the repository's own
  (`use_builtin_rules: false`) must state `ontology_iri`: there is no standard build to
  derive it from". Ingest fills them with `$(ONTBASE).owl`, a value this Makefile never
  forms, and the default ELK. Nothing this build runs reads either one:
  `Plan::reasoner` is read only by the `--plan-only` banner, and `Plan::ontology_iri`
  only by the merged-import code, which this plan never reaches.

## New findings

1. **`om make all IMP=false` keeps a stale release that `make all IMP=false`
   rebuilds.** Ingest puts every target built from a `mirror/` file into the `imports`
   group: `chebi_slim.owl` and `mirror/chebi.owl` get `when: [imports]`. `IMP=false`
   is taken as keep-imports in any plan. This Makefile never reads `IMP`. With
   `seed.txt` newer than the outputs:
   ```
   make -n all MIR=false IMP=false      →  robot annotate --input mirror/chebi.owl … (rebuilds)
   om make all MIR=false IMP=false      →  make: `chebi_slim.owl` pinned (IMP=false)
                                            [PASS] chebi_slim.owl          (exit 0, nothing built)
   ```
   The plan states `gating_flags: {MIR: 'true'}` and no `IMP`. P3 says an assignment
   the build never reads changes nothing, and here it changes the build.
2. **`[PASS]` is printed for a target that failed earlier in the same run.** When
   `mirror/chebi.owl.gz`'s fetch fails, the log reads
   `make: [FAIL] chebi_slim.owl: running target mirror/chebi.owl.gz: …`, then
   `[PASS] chebi_slim.owl`, then `Error: 1 target(s) failed: chebi_slim.owl` (exit 1).
   The aggregate `all` reaches `chebi_slim.owl` again. `run_target_recipe_inner` calls
   `held.succeed()` before doing the work, so dropping the claim records the target in
   `repo.built` even when it failed. The second visit's `claim()` then answers
   `Claimed::Built`, which returns `Ok` and is reported as a pass. The exit status is
   right; the report is not. It reproduces in 15 s with the plan's fetch URL pointed
   at a refused port (`logs/pass-after-fail.txt`).
3. Minor, recorded for completeness:
   - The plan's `fetch` step drops the recipe's `--retry 4 --max-time 200`. owlmake
     retries connection errors and 5xx answers (5 attempts) and has a 300 s read
     timeout, but no limit on the whole transfer.
   - After a cut-off transfer, curl leaves the partial `mirror/chebi.owl.gz` and
     owlmake leaves none. The next MIR=true run removes it either way.
   - owlmake's peak memory is about 1.4× ODK's: 8,925 MiB against 6,406 MiB
     (MIR=true) and 8,915 MiB against 6,636 MiB (MIR=false), with ODK capped at
     `-Xmx6G`.
4. Plan writing is deterministic: two clones gave byte-identical `owlmake.yaml`.

## Files here

- `owlmake.yaml`: the plan owlmake wrote at `6c01778` and built from.
- `logs/`: build logs (curl and progress-bar lines removed), sha256 lists, the
  `chebi_slim.obo` diff, the OWL API probe output, tree listings around `clean`, the
  MIR=false comparison, the bare-goal runs, and the evidence for the findings above:
  `imp-false.txt`, `pass-after-fail.txt` and `public_release-make-n.txt`.
- `harness/`: `tm` (wall time and peak RSS), `compare.sh` (per-file comparison, each
  side's file timed against its own checkout instant), `Probe.java` (OWL API iteration
  order and buckets), `rewrite_chemrof.py` (the 0.4.27 spelling check).
