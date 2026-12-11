# Readiness measurement: state when stopped (2026-12-11)

Stopped by the orchestrator part-way through the first repository. Nothing below is a verdict.

## Set-up
- `om`: release build of c02fc46 (clean worktree), `om 0.4.27`, sha256 2cce1a2c206786a54462009e47686605550c692702b7e9e5540104ab24ee9f35.
- Reference: `mirror.gcr.io/obolibrary/odkfull:v1.6.1` (GNU Make 4.3, ROBOT 1.9.10), `--network none`, `ROBOT_JAVA_ARGS=-Xmx6G`.
- Inputs fetched once: chebi.owl.gz 67,930,609 bytes sha256 31e4be6d…9da731; pr.owl.gz 40,041,498 bytes sha256 5c6f66fd…dd80b98.
- Harness: `harness/tm` (wall + peak RSS), `harness/ref.sh` (reference in the image).

## chebi_obo_slim @ c043814 — PARTIAL
Surface: CI `make all`; README `sh odk.sh make all` and `… MIR=false`; `om make --list-targets`:
`&`, all, chebi_slim.obo, chebi_slim.owl, clean, mirror/chebi.owl, mirror/chebi.owl.gz, public_release.

Measured: `all MIR=false TODAY=2026-12-11` only, same `mirror/chebi.owl.gz` copied into both trees.
- Reference: exit 0, 5m22s, 6,659 MB peak. Extract recipe ran once.
- owlmake, Makefile moved out, from the 175-line plan: exit 0, 285.5s, 8,916 MB peak.
  Log shows `chebi_slim.owl` run once, then `chebi_slim.obo` "is up to date" — so the recipe ran once here.
- Sizes only (NO cmp was run before the stop):
  - chebi_slim.owl: 136,941,011 both sides — same size, bytes NOT compared.
  - chebi_slim.obo: reference 40,627,747, owlmake 39,776,415 — DIFFERS (851,332 bytes smaller); cause not examined.
  - mirror/chebi.owl: 896,138,933 both sides — same size, bytes NOT compared.
- owlmake left a `.owlmake-odk-tmp/` directory in the tree; the reference leaves nothing extra.

Seen in the plan (owlmake.yaml here), not yet written up as issue drafts:
- a target literally named `&` (grouped target `a b &: …` misread), and the recipe duplicated under both outputs;
  the `chebi_slim.obo` copy has no `output:` on its obo convert.
- `public_release` lost its `ls -alt $(RELEASE_ASSETS)` line (3 steps where the Makefile has 4).
- `default_targets: [clean, mirror/chebi.owl.gz]`; `ontology_iri: …/chebi/obophenotype.owl` and `reasoner: ELK` appear though the Makefile states neither.

NOT measured: byte comparison; cause of the .obo difference; `make all` with MIR=true; bare `make`/`om make`;
the run with the Makefile in the tree; `clean`; `public_release`; reference self-agreement.

## pro_obo_slim @ 1998082 — nothing measured (cloned; odklite v1.6.1 and v1.2.30 pulled).
## bio-attribute-ontology (OBA) @ 0a8b7d8 — nothing measured (cloned only).
## EBISPOT/efo — nothing measured (clone finished; bf8123a not checked out).
