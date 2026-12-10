# make: a plan lists targets instantiated from a pattern rule whose prerequisite nothing can make, where make has no rule for them: MONDO's `tmp/remove_acute.ru` and 45 more across the reference repositories (v0.4.27)

**What happens.** MONDO at 73df374 has, in `src/ontology/mondo.Makefile`:

```make
../patterns/data/default/%_terms.txt: ../patterns/data/default/%.tsv      # :1684
tmp/remove_%.ru: ../patterns/data/default/%_terms.txt                     # :1687
dosdp-merge-%: ../patterns/data/default/%.owl tmp/remove_%.ru             # :1700
p1: dosdp-merge-acute                                                     # :1708
```

`../patterns/data/default/` holds `dependence_on_substance.tsv` and `poisoning.tsv`; there is no `acute.tsv` and no rule makes one. `p1` is the only line of either Makefile that mentions `acute`.

The resolved plan (dev at 9002ff3, `OwlmakeSpec::from_plan(repo.plan(&[]))`, 677 targets) carries the whole chain as targets with steps:

| target | needs | steps |
|---|---|---|
| `p1` | `dosdp-merge-acute` | 0 |
| `dosdp-merge-acute` | `../patterns/data/default/acute.owl`, `tmp/remove_acute.ru` | 6 |
| `../patterns/data/default/acute.owl` | `../patterns/data/default/acute.tsv`, `mondo-edit.obo` | 1 |
| `tmp/remove_acute.ru` | `../patterns/data/default/acute_terms.txt` | 11 |
| `../patterns/data/default/acute_terms.txt` | `../patterns/data/default/acute.tsv` | 1 |

and `tmp/remove_acute.ru` is in the plan's `transient_targets`. So the plan comes to name it through the explicit prerequisite `dosdp-merge-acute` of `p1`: the planner instantiates each pattern rule along the chain without asking whether the pattern's own prerequisite exists or can be made.

Run on that tree (measured):

```
$ om make tmp/remove_acute.ru
make: [FAIL] tmp/remove_acute.ru: no rule to make target `../patterns/data/default/acute.tsv`, needed by `../patterns/data/default/acute_terms.txt`
Error: 1 target(s) failed: tmp/remove_acute.ru
$ om make p1
[FAIL] dosdp-merge-acute: no rule to make target `../patterns/data/default/acute.tsv`, needed by `../patterns/data/default/acute.owl`
make: [FAIL] p1: `p1`: 1 of 1 check(s) failed: dosdp-merge-acute
```

Exit 1 both times; nothing is written.

**Reference.** GNU Make 4.3 (odkfull v1.6.1), `make -n` in the same checkout:

```
$ make -n tmp/remove_acute.ru
make: *** No rule to make target 'tmp/remove_acute.ru'.  Stop.
$ make -n dosdp-merge-acute
make: *** No rule to make target 'dosdp-merge-acute'.  Stop.
$ make -n p1
make: *** No rule to make target 'dosdp-merge-acute', needed by 'p1'.  Stop.
```

A pattern rule applies only where its prerequisites exist or can be made, so for make none of the four `acute` targets has a rule. Both tools fail; they differ in what they say exists. owlmake lists four targets make does not have (`--list-targets` and the plan file name them), and reports the failure one or two levels further down than make does.

**How many.** For every target of the resolved plan of each reference repository (9002ff3; CL 6f1366a 190 targets, ECTO 1578d5e 142, EFO bf8123a 121, MONDO 73df374 677, OBA 0a8b7d8 132, UBERON c2b056a 385) I ran `make -n TARGET` in a clean copy of the checkout and kept those answered exactly `No rule to make target 'TARGET'.  Stop.`:

- CL 0, OBA 0.
- ECTO 6: `../patterns/data/old_modules/{exposure_to_change_in_levels,activity,exposure_to_infection,prenatal,dietary_exposure_to_chemical_with_role,dietary_exposure_to_chemical}.omn`.
- EFO 13: `imports/{uberon,hp,cl,fbbt,obi,oba,chebi,go,ecto,gsso,fbbi}_bot.owl` (pattern `imports/%_bot.owl: mirror/%.owl imports/%_terms.txt`, `Makefile:69`), `components/d2p_hpoa.ttl`, `components/d2p_mondo-owl.ttl`.
- UBERON 2: `reports/basic-orphans`, `tmp/bundled-metazoan.owl_unsat.ofn`.
- MONDO 25: the four `acute` targets; `mirror/{gard,obo_orphanet,icd10,doid,snomed,mesh}.owl`; `gard.json`, `mesh.json`, `neoplasm-core.json`; `tmp/tbd_X.tbd`, `tmp/ps_slurp_X.obo`, `tmp/rest_slurp_X.obo` and `X_slurp` for X in ordo, omim, medgen.

46 in all. Not counted: MONDO's 25 `sources/{clock}/…` targets, which make answers "No rule" for only because the plan writes the run's date as `{clock}`.

What is measured is the count and the lists. What I did not do is establish the cause one by one: I read the rule only for the `acute` chain and for EFO's `imports/%_bot.owl`. Some of the 46 may be targets make has no rule for *in this tree under default flags* and would have one with a file a curator supplies or under another value of a switch; `make -n` cannot tell those apart, and a plan has to describe the build under every value of a switch (P3). A further 119 plan targets are answered `No rule to make target 'X', needed by …` (a missing prerequisite of a rule that does apply: ECTO 16, EFO 19, MONDO 81, CL 2, UBERON 1), which is the ordinary case and not this one.

**Expected.** The plan stands in for the Makefile, so its targets are the targets make has. Where a pattern rule's prerequisite neither exists nor can be made by any rule under any recorded switch value, make does not apply the rule, and the plan should not carry the instance: it is a step that can never run (CLAUDE.md, "Nothing in a plan should be inert"), and the target that asked for it should fail as make fails it, by the name make gives (`No rule to make target 'dosdp-merge-acute', needed by 'p1'`). Where the prerequisite is a file a curator may add, that needs deciding: either the instance is recorded and fails by the missing file's name when run (what happens today, P5), or it is not a target until the file is there.

**Code.** Read, not traced (line numbers at 41ef585): `MakeModel::rule_for` in `src/odk/makefile.rs:854` returns the pattern rule a target's name matches, and `plan_prerequisites` (`src/odk/planner.rs:2445`) with `expanded_prereqs` (`:4005`) instantiates it for the concrete target. I found no test there of whether the instantiated prerequisites exist or have a rule of their own, which is the test make applies before it uses a pattern rule.

---
_Generated by [Claude Code](https://claude.ai/code)_
