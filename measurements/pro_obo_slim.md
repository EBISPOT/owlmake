# pro_obo_slim: owlmake against ODK

Part 1 of EBISPOT/owlmake#172. Measured on 2026-12-19 (UTC).

## Result

- **The repository's CI line, `make all`, gives the same files from `owlmake.yaml`
  alone as ODK gives with the Makefile.** All seven files the build writes are
  byte-identical to ODK v1.6.1's, and every one of them was rebuilt by both sides.
  This was measured three times: with owlmake as `dev` was when the work began
  (3de70e6), with this branch's two fixes (27120a6), and on this branch merged with
  today's `dev` (8fb96db), which is what the pull request ships.
- **The plan freezes no release date.** Built from the plan alone with
  `TODAY=2026-12-15`, owlmake writes the `pr_slim.owl` and `pr_slim.obo` committed
  at 98464e6 byte for byte, and so does ODK v1.6.1.
- **The repository releases with ODK v1.6.1** (the image `odk.sh` runs), not the
  v1.2.30 its workflow names. The plan's `emulate_odk_version: 1.6.1` matches.
- **Two defects found**, each fixed here with a test that fails without the fix:
  1. a target whose prerequisite failed in the same run was built from the stale
     file of that name (fixed here in 4e9f48d);
  2. the plan declared an `imports` switch the Makefile never tests, so
     `IMP=false` kept `pr_slim.owl` and its chain where make rebuilds them
     (fixed here in 27120a6).

  The chebi_obo_slim measurement found the same two defects at the same time, and
  its fixes (46b5eda, 2c965b0) reached `dev` first. The merge takes dev's
  implementation of both. This branch's tests stay, and now guard dev's code for
  pro_obo_slim's shapes.
- Things for the owner to decide are listed at the end.

## What was measured

| | |
|---|---|
| Repository | obophenotype/pro_obo_slim `98464e68ba4c272b70b487f80272efb2817252e1`, the head of its default branch on 2026-12-19 (merge of #89; the issue looked at 1998082). Makefile at the root. |
| owlmake | `3de70e6` (origin/dev), binary sha256 `07cf2204…9bbc`. Also run: `4e9f48d` (sha256 `12a81890…3dad`; the defect 1 checks, and two full runs an upstream outage cut off), `27120a6` (sha256 `3626be04…afd9`) and the merge with `dev`, `8fb96db` (sha256 `0f095a82…51b4`). Each built with `cargo build --profile fast` from exactly the tree of its commit and copied out of `target/` before use, so no rebuild could replace it during a run. Each was shown to carry its change by what it does: 4e9f48d's and 8fb96db's refuse the target that needs a failed one (defect 1), and 27120a6's and 8fb96db's write the plan without `when: [imports]`. |
| ODK | `obolibrary/odklite:v1.6.1` (`sha256:655068c3994b92a8ecbc52866b902000f4a9bed8bbd27d2109e226f9680e5353`): ROBOT 1.9.10, GNU Make 4.3, OpenJDK 11.0.30, curl 8.5.0. Also `obolibrary/odklite:v1.2.30` (`sha256:3b55f1641d40ecd1ea595192cd7fa3eae754bb327367e81aa28c478299b0892f`): ROBOT 1.8.1, GNU Make 4.2.1, OpenJDK 1.8.0_292. |
| Upstream input | `http://purl.obolibrary.org/obo/pr.owl.gz` → `https://proconsortium.org/download/current/pro_reasoned.owl.gz`, Last-Modified 2026-09-15 19:44:00 GMT: 40,041,498 bytes, sha256 `5c6f66fd226fb15e617315f40b055dc370b848944a7f6d178336c4160dd80b98` in every download on either side. |
| Machine | 4 cores, 15 GB RAM. |

### Commands

ODK, as `odk.sh` runs it (its image, tag, heap and `/work` mount; no `-ti`), in a
fresh clone of 98464e6:

```sh
docker run --rm --network host \
  -e HTTPS_PROXY=http://127.0.0.1:34587 -e https_proxy=http://127.0.0.1:34587 \
  -v /root/.ccr/ca-bundle.crt:/ccr-ca.crt:ro -e CURL_CA_BUNDLE=/ccr-ca.crt \
  -e ROBOT_JAVA_ARGS='-Xmx6G' -e JAVA_OPTS='-Xmx6G' \
  -v "$TREE":/work -w /work obolibrary/odklite:v1.6.1 make all
```

The host network, proxy variables and CA bundle are only there so the recipe's
`curl` can reach purl.obolibrary.org from this sandbox. Nothing in the container
but `curl` used the network.

owlmake, in a second fresh clone of the same commit:

```sh
om make --plan-only --regenerate     # at the repository root
mv Makefile odk.sh ../stash/         # the Makefile and the ODK wrapper leave the tree
om make all
```

No `<id>-odk.yaml` or `<id>.Makefile` exists in this repository. `.github/workflows/build.yaml`,
`mirror/catalog-v001.xml`, `seed.txt` and `sparql/` are repository content and stayed.

Every file's modification time was compared with the instant its tree was checked
out (or, for the later scenarios, the instant that scenario started). A file not
written after that instant is reported as **carried**. Both trees were built in
the same order (ODK first), on the same UTC day, from the same commit, and the
download was checked to be the same bytes on both sides.

## Which ODK version the repository releases with

The two candidates are `obolibrary/odklite:v1.2.30` (`.github/workflows/build.yaml`)
and `v1.6.1` (`odk.sh`). It is v1.6.1:

1. **The release path is `odk.sh`.** The readme tells curators to run
   `sh odk.sh make all` (or `… MIR=false`) and commit the result. The workflow runs
   only on `workflow_dispatch` (its schedule is commented out), and no commit in
   the history was made by it: every release commit (`Update PR release`,
   `refresh slim …`, `Add … to seed.txt`) was made by a curator or by EMBL-EBI's
   term-adding bot.
2. **`odk.sh` was moved to v1.6.1 by the repository's owner** (96c3366, merged as
   #85 on 2026-09-15), the same day an empty `mirror/catalog-v001.xml` was added
   so that ROBOT 1.9 would read the gzipped mirror (94c6bc6). Every release since
   was made after that change.
3. **ODK v1.6.1 reproduces the committed release byte for byte.** Its `make all`
   output, with the release date 2026-12-19 replaced by 2026-12-15 (two
   occurrences each in `pr_slim.owl` and `pr_slim.obo`, none in the `.ttl`), is
   identical to the `pr_slim.owl` (100,712,797 bytes), `pr_slim.obo` (25,983,185)
   and `human-pr-mapping.ttl` (1,426,351) committed at 98464e6. With
   `TODAY=2026-12-15` it is identical with no replacement (scenario A below). The
   PRO file is dated 2026-09-15 (`Last-Modified`), so the releases since then were
   cut from the same `pr.owl.gz` as these builds.
4. **ODK v1.2.30 cannot build the repository as it is.** Its `make all` fails
   (exit 2) at `human-pr-mapping.ttl`: `robot query` (ROBOT 1.8.1, Java 8) dies
   with `java.lang.OutOfMemoryError: GC overhead limit exceeded` under `odk.sh`'s
   6 GB heap, after 1,066 s. The workflow sets no heap at all. Its RDF/XML differs
   from v1.6.1's from the first conversion on: `mirror/pr.owl` is 1,279,414,717
   bytes against 1,005,288,163 (first difference at byte 460, line 10) and
   `mirror/pr-mapping-filtered.owl` 599,194,784 against 495,901,870 (byte 469,536,
   line 16,504). It never reached `pr_slim.owl`, so its slim files in that tree
   are the committed ones, carried.

The plan owlmake writes says `emulate_odk_version: 1.6.1` (read from `odk.sh`'s
`ODK_TAG=${ODK_TAG:-v1.6.1}`), and so emulates ROBOT 1.9.10, the ROBOT of that
image. The issue's note that the plan said 1.2.30 is out of date: since the
wrapper beside the Makefile is read before the workflows, the plan says 1.6.1.

## The comparison set

`om make --list-targets` (identical with the Makefile in the tree and without it,
and identical across the three owlmake builds):

```
all  clean  human-pr-mapping.ttl  mirror/pr-mapping-filtered.owl  mirror/pr-pre.owl
mirror/pr.owl  mirror/pr.owl.gz  pr_slim.obo  pr_slim.owl
```

Files written by ODK: the seven files below. Files written by owlmake: the same
seven, plus `owlmake.yaml` (the plan, written in step 2) and its working
directory `.owlmake-odk-tmp/` (see observations). The comparison set is the union:
nine targets and the files they name.

## `make all`: ODK v1.6.1 against `om make all` from the plan alone

| Target | File | ODK v1.6.1 | owlmake 3de70e6 | owlmake 27120a6 | owlmake 8fb96db | Verdict |
|---|---|---|---|---|---|---|
| `mirror/pr.owl.gz` | same | 40,041,498, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `mirror/pr.owl` | same | 1,005,288,163, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `mirror/pr-mapping-filtered.owl` | same | 495,901,870, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `human-pr-mapping.ttl` | same | 1,426,351, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `mirror/pr-pre.owl` | same | 1,007,161,775, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `pr_slim.owl` | same | 100,712,797, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `pr_slim.obo` | same | 25,983,185, rebuilt | rebuilt | rebuilt | rebuilt | identical |
| `clean` | none | ran | ran | ran | ran | phony (`.PHONY: clean`): names no file on either side |
| `all` | none | — | — | — | — | no recipe: names no file on either side |

Each owlmake column is a fresh checkout built with that binary and compared with
the ODK build file by file (sha256 of every file).

No file was carried: each of the seven was written after its tree's checkout by
both sides. Neither side left a temporary file (`pr_slim.owl.tmp.owl`,
`pr_slim.obo.tmp.obo`).

| | ODK v1.6.1 | owlmake 3de70e6 | owlmake 27120a6 | owlmake 8fb96db |
|---|---|---|---|---|
| exit status | 0 | 0 | 0 | 0 |
| wall time | 1,110 s ¹ | 896 s | 845 s | 859 s |
| memory | 9,923 MB cgroup peak (page cache included) | 11,552 MB peak RSS | 11,547 MB peak RSS | 11,544 MB peak RSS |

¹ The ODK run shared the CPU with an owlmake compile for its first few minutes.

## Other command lines

Each was run on both sides in the same tree state, ODK first, owlmake from the
plan alone with the 27120a6 binary. The whole sequence (`make all`, then A to D)
was run again with the merge's binary, 8fb96db, in a fresh checkout, and compared
with the ODK files by their recorded sha256: every file came out the same as
with 27120a6.

**A. `-W human-pr-mapping.ttl all MIR=false IMP=false TODAY=2026-12-15`**, after the
`make all` above. This checks three things at once: the release date as a run
input, `IMP` (a name the Makefile never reads), and the incremental rebuild below
a file assumed new.

| File | ODK v1.6.1 | owlmake 27120a6 | owlmake 8fb96db | Verdict |
|---|---|---|---|---|
| `mirror/pr-pre.owl` | 1,007,161,775, rebuilt | rebuilt | rebuilt | identical |
| `pr_slim.owl` | 100,712,797, rebuilt | rebuilt | rebuilt | identical, and identical to the file committed at 98464e6 |
| `pr_slim.obo` | 25,983,185, rebuilt | rebuilt | rebuilt | identical, and identical to the file committed at 98464e6 |
| `mirror/pr.owl.gz`, `mirror/pr.owl`, `mirror/pr-mapping-filtered.owl`, `human-pr-mapping.ttl` | carried | carried | carried | identical: up to date (or assumed new) on both sides, rebuilt by neither |

Exit 0 on all three; ODK 461 s, owlmake 405 s (10,222 MB) and 405 s (10,223 MB). owlmake 3de70e6's plan
would have kept `pr_slim.owl` here (defect 2).

**B. The readme's curator line after a curation edit.** `PR:000000005` (TGF-beta
receptor type II, a PRO class not yet seeded) inserted into `seed.txt` in sorted
order, the same bytes on both sides (sha256 `24dca36b…`), then `all MIR=false`.

| File | ODK v1.6.1 | owlmake 27120a6 | owlmake 8fb96db | Verdict |
|---|---|---|---|---|
| `mirror/pr-mapping-filtered.owl` | 495,925,351, rebuilt | rebuilt | rebuilt | identical |
| `human-pr-mapping.ttl` | 1,426,577, rebuilt | rebuilt | rebuilt | identical |
| `mirror/pr-pre.owl` | 1,007,162,070, rebuilt | rebuilt | rebuilt | identical |
| `pr_slim.owl` | 100,712,965, rebuilt | rebuilt | rebuilt | identical (holds the new term) |
| `pr_slim.obo` | 25,983,267, rebuilt | rebuilt | rebuilt | identical (holds the new term) |
| `mirror/pr.owl.gz`, `mirror/pr.owl` | carried | carried | carried | identical: kept under `MIR=false` by all |

Exit 0; ODK 780 s, owlmake 27120a6 640 s (10,221 MB). The 8fb96db run was
stopped by this session's 30-minute limit on a background job after it had
rebuilt the first three files, while it was reading `mirror/pr-pre.owl` for
`pr_slim.owl` (nothing half-written); the same command line run again found those
three up to date and built the slim files (exit 0, 156 s). Its column counts
everything written since the first of the two runs started.

**C. Bare `make`** (the default goal: `mirror/pr.owl.gz`, which needs `clean`).
Both sides removed `mirror/pr.owl` and `mirror/pr-mapping-filtered.owl` and fetched
`mirror/pr.owl.gz` again (identical, 40,041,498 bytes); both left
`mirror/pr-pre.owl` and the slim files as they were. Exit 0 on both sides, with
either owlmake binary.

**D. `make clean`.** Both sides removed `mirror/pr.owl.gz`; afterwards the two
trees hold the same files, apart from the build files themselves (`Makefile` and
`odk.sh` on one side, `owlmake.yaml` and `.owlmake-odk-tmp/` on the other). The
same with either owlmake binary.

**E. `make all MIR=false` in a fresh checkout** (the curator line before any mirror
exists): both fail and write nothing, with the fix; see defect 1. GNU Make 4.3 on
the host (the version in the image) was the reference for this one.

**F. `make refresh-imports`** (#134): owlmake now refuses it, `no rule to make
target 'refresh-imports'`, as make does.

## What could not be run

- **ODK v1.2.30 to the end.** It runs out of memory at `robot query` under
  `odk.sh`'s 6 GB heap (above). A larger heap than either entry point gives was
  not tried: neither of the repository's own ways of running it could produce a
  release with it.
- **The workflow itself.** Its `make all` line was run in its image; its checkout
  and `create-pull-request` steps were not.
- **Two of the re-measurement runs** hit an outage of proconsortium.org (HTTP 503
  on all five attempts, while curl, direct and through the proxy, also failed).
  Both stopped at the download and wrote nothing else; the run was repeated once
  the host answered again, and that run is the one reported above. They did show
  the first fix at work (4e9f48d's binary): `pr_slim.obo` was refused ("not
  remade because of errors: `pr_slim.owl` failed in this run") and stayed the
  committed file (sha256 `c76a10d2…2b73`).

## Defects found, and the fixes that ship

Both defects were found on pro_obo_slim and fixed on this branch. The
chebi_obo_slim measurement (#279) found the same two at the same time, and its
fixes reached `dev` while this branch was measuring. Merging `dev` (8fb96db) took
dev's implementation of both as it is, so the code this pull request adds is its
tests, which cover pro_obo_slim's shapes. Each of those tests failed without its
fix on this branch, fails on the merge with dev's fix taken out, and passes on the
merge. The measurements were then run again with the merge's binary.

### 1. A target whose prerequisite failed was built from the stale file

Fixed here in 4e9f48d; ships as dev's 46b5eda.

`om make all MIR=false` in a fresh checkout, the readme's curator line run before
any mirror exists:

- GNU Make 4.3: `No rule to make target 'mirror/pr.owl.gz', needed by
  'mirror/pr.owl'.  Stop.`, exit 2, nothing written; with `-k`, `Target 'all' not
  remade because of errors.`, exit 2, nothing written.
- owlmake 3de70e6: `pr_slim.owl` failed (`mirror/pr.owl.gz` is pinned by MIR=false
  but is not present), and then `pr_slim.obo` was rebuilt from the committed
  `pr_slim.owl`; exit 1.
- owlmake 4e9f48d and 8fb96db: `pr_slim.obo` fails as well (8fb96db's words:
  `` `pr_slim.owl` failed earlier in this run ``); exit 1; `pr_slim.owl` and
  `pr_slim.obo` unchanged (sha256).

Cause: `all` splices into the goals `pr_slim.owl` and `pr_slim.obo`. The recipe
path marked a target built before running it and did not record its failure, so
the second goal found the first "built" and compared mtimes against the committed
file. A failed target is now recorded, and a claim of it answers `Failed` on every
later path. Tests: `tests/recipe.rs`
`a_target_that_needs_one_that_failed_is_not_remade` (the PRO shape, with and
without `-k`, one job and two, with the Makefile and from the plan alone) and
`targets_that_share_a_failed_prerequisite_are_not_remade` (two goals sharing a
prerequisite whose recipe fails, under `-k`).

### 2. An `imports` switch the Makefile never tests

Fixed here in 27120a6; ships as dev's 2c965b0, which covers `PAT` and the run's
`IMP=`, `MIR=` and `PAT=` as well.

The Makefile tests `MIR` and never `IMP`, and the repository has no imports. The
plan nevertheless stated `when: [imports]` on `mirror/pr.owl`,
`mirror/pr-mapping-filtered.owl`, `human-pr-mapping.ttl`, `mirror/pr-pre.owl` and
`pr_slim.owl`, because ingest put every target made from a file under `mirror/`
into the imports group. On PRO, with `human-pr-mapping.ttl` assumed new:

- GNU Make 4.3, `make -n -W human-pr-mapping.ttl all MIR=false IMP=false`: runs the
  merge, the extract and the OBO conversion (`IMP` is a name it never reads).
- owlmake 3de70e6 with its plan: `` `pr_slim.owl` pinned (IMP=false) ``,
  `` `pr_slim.obo` is up to date ``, exit 0, nothing rebuilt.
- owlmake 27120a6 and 8fb96db: the regenerated plan loses exactly those five
  `when: [imports]` lines (92 lines → 87, nothing else changes; the two binaries
  write the same plan), and the same command line rebuilds the three files,
  byte-identical to ODK's (scenario A).

Test: `tests/plan_only.rs` `a_switch_the_configuration_never_tests_pins_nothing`
(a Makefile that tests `MIR` but not `IMP`, with the Makefile and from the plan
alone).

## Observations and decisions for the owner

1. **owlmake leaves `.owlmake-odk-tmp/` in the repository: 9 files, 1,412,549,027
   bytes** after `om make all`: an OFN copy of each ontology it built
   (`pr.owl`, `pr-mapping-filtered.owl`, `pr-pre.owl`, `pr_slim.owl`), a cache
   record for each, and a `.gitignore` holding `*`. ODK leaves nothing, and
   `om make clean` does not remove it. Git ignores it, so the workflow's
   create-pull-request step commits what it would after `make all`. It is a
   deliberate cache, invalidated for each owlmake binary; listed because it is
   1.4 GB of disk on a CI runner that make does not use.
2. **The plan states an ontology IRI and a reasoner the Makefile never mentions**:
   `ontology_iri: http://purl.obolibrary.org/obo/pr/obophenotype.owl` (made as
   `$(ONTBASE).owl`) and `reasoner: ELK`. No artefact carries that IRI, and in
   this build nothing reads either field but the `--plan-only` display (the IRI
   is read for a merged import, and there is none). The loader refuses a file
   with `use_builtin_rules: false` that does not state `ontology_iri`, so ingest
   has to invent one. Decision: may a build of the repository's own leave these
   out, so its plan holds nothing inert?
3. **`catalog_file: catalog-v001.xml` names a root catalog the repository does not
   have.** Its catalog is `mirror/catalog-v001.xml`, beside the gzipped mirror,
   added so that ROBOT 1.9 would read the `.gz` input (94c6bc6). Since dc1c948
   every plan names the conventional catalog and an absent one is read as none, so
   this changes nothing here: the mirror catalog is empty and PRO imports nothing.
4. **A failure is recorded by fewer paths than answer it.** On the merge, a
   recipe target, a target's own steps and a release artefact record their own
   failure; the release path's prerequisite walk, mirrors, the pattern stage and
   pipeline inputs answer `Failed` for a recorded target but mark a target visited
   before building it and do not record a failure of their own. This branch's
   4e9f48d recorded those too, while the claim was still held; the merge dropped
   that for dev's version. No pro_obo_slim command line reaches those paths, and
   no failing case was constructed, so this is a question, not a finding.
5. **owlmake goes on after a failed goal without `-k`.** This is deliberate (so a
   QC roll-up reports every check), and after defect 1 the files written are
   make's: nothing is built from a failed target. owlmake exits 1 where make
   exits 2; the workflow only tests for non-zero.
6. **owlmake's `curl` does not read `HTTPS_PROXY`/`https_proxy`/`NO_PROXY`; curl
   does.** In this sandbox the direct route worked whenever the host was up, so it
   made no difference to any run here. In a network that only lets the proxy out,
   `make all` would download and `om make all` would not. Not fixed: no failure
   here showed it.
7. **`variables: ANNOTATE_ONTOLOGY_VERSION` holds the Makefile's value with `$@`
   expanded to nothing** (`annotate -V …/releases/{version}/ --annotation
   owl:versionInfo {version}`). Only its presence is read (it decides the OBO
   Graphs `meta` shape); the `pr_slim.owl` step carries the full version IRI in its
   own fields.
8. **Memory.** owlmake peaked at 11.5 GB resident on `make all`; ODK's ROBOT runs
   under the 6 GB heap `odk.sh` gives it (9.9 GB cgroup peak, page cache
   included). The repository is public, so its GitHub-hosted runner (the standard
   Linux one) has 16 GB.
9. Outside owlmake: the repository's workflow names an image (`odklite:v1.2.30`)
   that cannot build the repository as it stands. Nothing in owlmake depends on
   it, since the plan emulates v1.6.1.
