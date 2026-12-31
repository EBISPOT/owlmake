# Small Makefiles beside GNU Make

`compare.py` runs each Makefile of a set three ways: with GNU Make, with `om make` and the Makefile there, and with
`om make` from the plan alone. It compares the files left behind, the lines printed and the exit status.

```sh
cargo build --profile fast
mkdir -p /tmp/sets && cd /tmp/sets
python3 <repo>/scripts/make_parity/sets/both.py                                   # writes both.txt
OM=<repo>/target/fast/om CMPFLAGS=none python3 <repo>/scripts/make_parity/compare.py both.txt > both.new
tail -1 both.new                                                                  # {'ok': …, 'DIFF': …, 'REFUSED': …}
python3 <repo>/scripts/make_parity/changed.py both.old both.new                   # what one binary lost against another
python3 <repo>/scripts/make_parity/compare.py both.txt CASE… -v                   # some cases, with the plan
<repo>/scripts/make_parity/plans.sh OM REPOS OUT                                  # the plans of real repositories
```

- `OM` is the binary, `MAKE` the make (4.3 was the measure), `PAR` how many cases run at once (6).
- `CMPFLAGS=none` leaves what is printed out of the comparison. Every count below was taken so.
- Folders are compared as files are; `owlmake.yaml` and the Makefiles are not.
- `pmod.py` reads `both.txt` and is run after `both.py`, in the same folder. `q.py` prints its set: `q.py > q.txt`.
  Every other one writes `<name>.txt` where it is run. The random ones have a fixed seed.

## The sets, and what came out as make's

On 427d7aad, but where a commit is named.

| Set | Makefiles | Builds | As make's | What it is |
|---|---|---|---|---|
| `both.py` | 216 | 4,752 | 4,752 | A fetching recipe that tests `MIR`, `IMP` or both, each default, each `else` (#1154) |
| `asks.py` | 384 | 12,288 | 12,288 | That test in the mirror's rule or in the name's, under a conditional or not |
| `pmod.py` | 144 | 3,168 | 3,168 | The Makefiles of `both` with the module made by a pattern rule |
| `nor.py` | 104 | 1,872 | 1,872 | A mirror's rule without a recipe |
| `way.py` | 286 | 3,132 | 3,132 | Files on the way under switches (#1071) |
| `mo2.py` | 240 | 6,528 | 6,528 | Two switches (#1106); reads `mo.py` beside it |
| `mo.py` | 448 | 8,064 | 8,064 | Another rule, or none, for a mirror under the other value of `MIR` |
| `gm.py` | 272 | 5,984 | 5,984 | Mirrors |
| `grp.py` | 150 | 3,600 | 3,600 | One recipe for several targets (#1070). On b101cfe4 |
| `ord.py` | 220 | 2,200 | 2,200 | The order things are made in (#1107). On b101cfe4 |
| `int.py` | 260 | 3,640 | 3,640 | `.INTERMEDIATE`, `.SECONDARY` and files that are there: the third line of #1186 |
| `q.py` | 256 | 2,048 | 1,460 | A default a line gives a target; 80 are refused by name. On b101cfe4 |
| `say.py` | 192 | 4,224 | 4,182 | A rule that only prints for a mirror (#1124); the 42 others are all `-j2`. On 0fcb9748 |
| `job.py` | 24 | 3,456 | 3,280 | Releases under one to three jobs (#1038); takes about 12 minutes. On 0fcb9748 |
| `i1088.txt` | 6 | 66 | 64 | `private` defaults (#1088); two are refused by name. On b101cfe4 |
| `two.txt` | 8 | 128 | 126 to 128 | One recipe, two targets; `-j4` writes one log in either order. On b101cfe4 |
| `found.txt` | 7 | 18 | | A small Makefile for #1218, for four of the five lines of #1219 (the fifth is of `--list-targets`), and two for the third line of #1186. On 0fcb9748 |
| `left.txt` | 34 | 182 | 182 | A Makefile or more for each line of #1267, #1219, #1225 and #1268, and what is near them. |
| `ignored.py` | 154 | 1,484 | 1,484 | A line that fails in the recipe of a mirror, a module or a target, as it is, under `-i` and under `-k` (#1225). On 289784bd |
| `bare.py` | 144 | 864 | 864 | A build that names no target, by what its first rule makes and what of it fails (#1225, #1268). On 289784bd |
| `writes.py` | 180 | 2,160 | 2,144 | A name that writes its mirror itself (#1219); the 16 others ask for `mirror-z` where `MIR=false` takes its rule. On 289784bd |
| `ages.py` | 216 | 1,296 | 1,296 | A target, a mirror or a module that what it needs writes on the way. On 289784bd |
| `chains.py` | 1,664 | 6,656 | 6,656 | Files on the way one behind another, there or not, by the line that says so. On 6f34972b |
| `missed.py` | 972 | 3,888 | 3,888 | A file on the way that no rule makes, or that a pattern fits with no file to make it of (#1268). |

Small differences move between two runs of one binary where recipes run side by side and write one log (`two`, `say`):
run the case again on both binaries before calling it lost.

## The sets of `needs_and_ways.py`

`beside_make.py` builds these the same three ways, and keeps what make did for the next binary. It tells a build that
exits with 0 where make fails (`silent`) from one that stops where make does not (`stops`), and a value that is refused
by name (`refused`) from both.

```sh
cd <repo>/scripts/make_parity
python3 needs_and_ways.py --list                                                  # the sets, and how many builds each is
python3 beside_make.py run needs --om <repo>/target/fast/om --into needs.new.json
python3 beside_make.py count needs.new.json needs.old.json                        # beside another binary's results
python3 beside_make.py show needs CASE --om <repo>/target/fast/om --plan          # one case, with the plan
```

The sets whose name ends in `-1.7` are held to GNU Make 4.4.1, which `--make-4.4.1` names.

On 2699d231:

| Set | Makefiles | Builds | As make's | What it is |
|---|---|---|---|---|
| `needs` | 1,080 | 25,920 | 25,882 | What a target needs that a switch takes the only rule of (#1218) |
| `phony-names` | 520 | 10,400 | 10,400 | A name that a line calls phony under a switch, by where the line and the rule stand |
| `put-in-place` | 96 | 4,800 | 4,800 | A target without a recipe that what it needs puts in place (#1219) |
| `left-copies` | 56 | 6,912 | 6,912 | An old copy of a file on the way (#1165, #1166) |
| `left-copies-1.7` | 56 | 6,912 | 6,912 | The same under ODK 1.7 |

`both` and `int` came out whole on it (4,752 and 3,640), as did `way` (3,132); `asks` 12,264 and `nor` 1,852.

## The sets of `run_values.py`

What a run names on its command line, has in its environment and asks for. `build_run_values.py` builds these the same
three ways, with the environment of each run its own. It tells a target that was refused before anything was written
(`refused`) from one that failed after (`stops`) and from a Makefile no plan was written of (`no-plan`), and counts apart
the builds that fail on both sides (`fails`).

```sh
cd <repo>/scripts/make_parity
python3 run_values.py                                                                      # the sets
python3 build_run_values.py run origin --om <repo>/target/fast/om --into origin.new.json
python3 build_run_values.py run halves --every 4 --om <repo>/target/fast/om --into halves.new.json
python3 build_run_values.py count origin.new.json origin.old.json                          # beside another binary's results
python3 build_run_values.py list origin.new.json files                                     # which, and what differs
python3 build_run_values.py show origin half/both V=1 --om <repo>/target/fast/om --plan    # one run, with the plan
```

On c1ccaf68:

| Set | Makefiles | Builds | As make's | What it is |
|---|---|---|---|---|
| `one-file` | 4,008 | 33,984 | 24,668 | Two needs of a target that may be one file (#1227); 544 leave other files |
| `halves --every 4` | 396 | 23,760 | 15,186 | What the halves of a conditional give a variable, with and without a blank (#1247, #1248) |
| `origin` | 150 | 3,398 | 3,302 | `$(origin …)` and `$(MAKECMDGOALS)` (#1260) |
| `lists` | 198 | 3,960 | 2,394 | A list a run fills, counted, filtered and asked for one name (#1248) |
| `added-to --every 4` | 120 | 3,840 | 2,100 | A default a line adds to (#1248) |
| `robot-merge` | 24 | 288 | 198 | What `robot merge` is given of `$^` (#1227) |

Of the 21,382 others, 544 leave other files, 770 fail on both sides, 400 are of Makefiles no plan was written of, and
19,668 are refused, 70 of them after something was written. None ends with 0 where make fails.

`files` and `silent` must not grow: the build says nothing. The 544 are files on the way that make keeps or removes
otherwise (#1293). Shapes that are still refused are in #1294.

## The lines of the workflows

`workflow_lines.json` holds the 78 `make` lines of the workflows of fourteen repositories, as they write them.
`workflow_lines.py` says each with `om make -n` from the plan alone, in a bare environment and in a GitHub runner's, and
compares two binaries by the exit status and by what is printed. Run both on one day: some lines print the date.

```sh
python3 workflow_lines.py run OM REPOS new && python3 workflow_lines.py run OM.OLD REPOS old
python3 workflow_lines.py compare old new                                                  # 156 runs, 0 differ
python3 workflow_lines.py collect REPOS                                                    # what the workflows have since
```

REPOS holds a checkout of each under its name in the file, as for `plans.sh`. One line fails in both environments: RO's
`merge_template`, which RO has no rule for.

`lost.py` runs these sets on one binary, and on another each Makefile that has a build that is not as make's. On 427d7aad
beside c1ccaf68: `needs` 25,920 of 25,920, `phony-names` 10,400, `left-copies` 6,912, `put-in-place` 4,800, `on-the-way`
5,974 of 6,000, `released` 4,790 of 4,800 and `kept-lines` 12,736 of 12,800, with none lost. **`mirrors`: 17,070 of 18,000,
with 240 lost and 56 won.** `lost_mirrors.json` names the 240, by Makefile and run, and `lost_mirrors.txt` has the first of
them made small by `shrink.py`.

## A mirror's rule and `MIR`

A run with `MIR=false` has one of two mirrors, and the plan says which:

- **Its rule goes.** A conditional on `MIR` holds the rule. The run has no rule for the mirror, and what needs one that
  is not there fails. The plan says nothing of it (the flags below are false).
- **Its rule stands and does nothing.** No conditional holds it and its recipe asks for `MIR` as it runs. The run goes
  past the mirror, there or not. This is `mirror_tests_its_switch: true`.

`mirror_outside_its_switch` says that a run with `MIR` off makes the mirror by its rule all the same, and may stand
beside the other (OBA's `mirror/obi.owl` under `MIR=false`). `mirror_tests_imports` says that the recipe asks for `IMP`,
and says nothing of `MIR`.

| Where | What it does |
|---|---|
| `mirror_tests_its_switch`, `attach_mirror_branches`, `made_by_nothing` in `src/odk/planner.rs` | Say which it is, and state each case of the switches whole (`mirror_branches`) |
| `ImportPlan`, `MirrorBranch` in `src/plan/mod.rs` | A case with needs and no steps is a rule without a recipe (`mirror_has_no_recipe`); one with neither is no rule |
| `ruleless`, `has_no_mirror_rule` in `src/build/mod.rs` | Which mirrors and modules a run has no rule for |
| `mirror_targets` in `src/cmd/make.rs` | What `--list-targets` leaves out |

Take the flag from the rule as it is in the run and not from the recipe alone: a flag that said "the recipe asks for
`IMP`" for both lost 68 builds of `mo2`.

## Files on the way that are there

| Where the run comes to it | What becomes of it |
|---|---|
| First for a target that needs it | A file like any other: made again where it is older than what it is made from, and kept |
| First behind another on the way that is not there, and a pattern rule makes it | On the way: made again only with what needs it, after all else that is needed, and removed though it was there before |
| The same, in a build that follows ODK 1.7 | One that the run did not make stays |

`Repo::look_at` in `src/build/folders.rs` notes which it is at the first look, and `sweep_transients` in
`src/build/mod.rs` goes by it. A file that patterns alone name is always one of the first kind.
