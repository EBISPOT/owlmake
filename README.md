# owlmake

owlmake is an ontology building stack implemented as a single portable Rust binary, `om`. It was designed to build the [Experimental Factor Ontology (EFO)](https://github.com/EBISPOT/EFO) and its dependencies performantly, on modest hardware, and without a VM/Docker. It can also build many of the ontologies from the OBO Foundry with identical results to the ODK builds.

owlmake uses [`horned-owl`](https://github.com/phillord/horned-owl) and [`whelk-rs`](https://github.com/INCATools/whelk-rs)

## Installation

1. Download the correct binary for your architecture from the [Releases page](https://github.com/EBISPOT/owlmake/releases). For example:

```
wget https://github.com/EBISPOT/owlmake/releases/latest/download/om-macos-arm64
```

2. Rename it to `om` and make sure it's on your `PATH` and executable. For example:

```
chmod +x om-macos-arm64
mv om-macos-arm64 ~/.local/bin/om
```
   
## Usage

### To build ontologies

From the repository of the ontology you want to build, run `om`. Targets will be discovered from the existing ODK setup (yaml/makefiles) and the build executed; nothing is written into the repository but what the build produces. To write the build down as `owlmake.yaml`, run `om make --regenerate` (with `--plan-only`, without building). A repository that keeps that file builds from it: while the ODK setup is still there, each build first checks that the file is what the setup generates and fails if it is not, and once the setup is deleted the file is all there is. For example, to build the [Ontology of Biological Attributes (OBA)](https://github.com/obophenotype/bio-attribute-ontology):

```
git clone https://github.com/obophenotype/bio-attribute-ontology
cd bio-attribute-ontology
om
```

**Much of the existing ODK is functionally mirrored by the `om` binary itself (the majority of `robot`, `sssom`, `owltools`, `dosdp-tools`, `odk-helper`), so for many existing ontologies there are no environmental dependencies.** You can build ontologies like EFO and CL out of the box without Docker, Java, or Python.

Notable exceptions are ontologies using Python scripts as part of their build, e.g. uPheno, which uses Python and Pandas, and UBERON, whose bridge rules come from a Python script that reads YAML with PyYAML; none of these is supplied as part of the single `om` binary. For this reason Docker images are also provided, as a compact alternative to the ODK image (2.81 GB for `odkfull`):

- the **default** image bundles just `om`, with `robot`/`jq`/`sssom` shims on the `PATH` — **~38 MB**. This builds every ontology `om` handles natively (EFO, CL, …).
- the **`with-python`** image adds a Python 3 runtime plus Pandas (and NumPy) and PyYAML for the ontologies that shell out part of their builds to Python, and `git` for the recipes that diff against a release — **~200 MB**.

Both are published to GitHub Container Registry for `linux/amd64` and `linux/arm64`:

```
docker pull ghcr.io/ebispot/owlmake                # default (slim)
docker pull ghcr.io/ebispot/owlmake:latest-python  # with a Python runtime
```

Or build them yourself from this repo:

```
docker build -t owlmake .                              # default (slim)
docker build -t owlmake:python --target with-python .  # with a Python runtime
```

### Building specific targets

By default every release artefact is built, in the ontology's own directory (`src/ontology`); `om prepare-release` is what copies them to the root of the repository. To build only some, name them as targets as in `make`. Targets are matched by filename, artefact name, or export format. For OBA:

```
om oba.owl               # the primary product
om oba-base.owl oba.obo  # the base module and the OBO export
om full simple           # by artefact name
```

### Refreshing imports

ODK ontologies pull external terms (PR, CHEBI, GO, …) into `imports/`. owlmake reuses the committed import modules by default; to re-mirror them from upstream and regenerate the modules, run the `refresh-imports` command (`--exclude-large` skips imports flagged `is_large_import`):

```
om refresh-imports                 # ODK `refresh-imports`
om refresh-imports --exclude-large # ODK `refresh-imports-excluding-large`
om all-imports                     # rebuild every individual import module
```

### ODK targets

ODK's standard Make targets are available as top-level owlmake commands:

```
om prepare-release   # build what the release needs — checks, reports, artefacts — then publish it (ODK `prepare_release`)
om refresh-imports   # rebuild imports from upstream
om test              # run the repository's QC checks
om update-repo       # bring the repository's files into step with owlmake.yaml
om all               # `om make all`: the checks, reports and artefacts, left in `src/ontology`
```

They are targets of the repository's own build, as they are under `make`: where it has no `all` or no `prepare_release`, `om` says that there is no rule to make it and builds nothing. Each takes the same `VAR=value` switches as `om make` (`om test IMP=false MIR=false`). After adding or removing an import or a component in `owlmake.yaml`, `om update-repo` updates the edit file's imports and the XML catalog to match and creates the placeholder files, as ODK's `update_repo` does.

Any other target defined in the repo's Makefile is dispatched too — `om <target>` interprets that target's recipe (and its prerequisites). Targets owlmake doesn't replicate (`seed`-style scaffolding) report a clear error rather than doing the wrong thing.

One thing is different from `make` on purpose. owlmake makes the downloads of a recipe's `curl` and `wget` lines itself, and one that fails, including one the server answers with an HTTP error such as a 404, fails the target and leaves no file. Under `make`, `curl` without `-f` saves the error page as if it were the download and succeeds, `wget -O` leaves an empty file, and a failed download at the start of a pipeline (`curl URL | sort > file`) goes unnoticed. What a recipe says about failure still holds: with `|| true` the build goes on without the file, and a fallback after `||` runs. A script of the repository's own that runs `curl` decides for itself what a failure means.

### Instructions written for the ODK

A repository's documentation, its workflows and its `AGENTS.md` often give commands for the ODK: `sh run.sh make …`, `robot merge …`, `dosdp-tools generate …`. `om odk-mapping` prints what to run in place of each — the wrapper, the targets, ROBOT's commands and those of its plugins, and the other programs of the ODK's image — and names what `om` has nothing for. It is about a page, for a person to read or to give to an agent that has only `om`:

```
om odk-mapping
```

### Starting a new ontology

`om seed` scaffolds a starter `owlmake.yaml` for a new ontology:

```
om seed --id myont
```

This writes a short `owlmake.yaml` asking for the standard build of `myont` over `myont-edit.obo` — its primary and base products in OWL, OBO and JSON — which a bare `om` then builds. Every `owlmake.yaml` is the same kind of file: the repository's options for the standard build (`release_artefacts`, `import_group`, `components`, …) plus whatever it states outright — a target of its own under `targets`, a `version`, the output conventions it emulates — each of which overrides what the standard build derives. A repository whose build is all its own says `use_builtin_rules: false` and states everything; `om make --plan-only` prints the resolved plan either way.

### As a ROBOT implementation

`om` can be used as a drop in robot implementation for many commonly used commands. For example:

```
om reason -i oba-full.owl --reasoner elk -o reasoned.owl
om reduce -i reasoned.owl -o reduced.owl
om extract -i oba-full.owl --method BOT --term-file seed.txt -o module.owl
om convert -i oba.owl -o oba.obo
om diff --left oba-released.owl --right oba.owl
```

The *real* `robot` is not required for this, nor are Java, Python, or Docker.

## Language bindings (Python and JavaScript)

Everything owlmake does is also available as a library, through native
bindings that wrap the same Rust core (`owlmake::api`).

Python ([`crates/owlmake-py`](crates/owlmake-py), pyo3 — build and install from the repo with `pip install ./crates/owlmake-py`):

```python
from owlmake import Ontology, load, save

ont = load("hp.obo")
ont.add_axioms("Declaration(Class(:D))\nSubClassOf(:D :A)")
ont.reason("elk")                       # or "hermit" for full OWL 2 DL
for sub, sup in ont.subclass_pairs():
    ...
save(ont, "hp.owl")
```

```python
import owlmake
owlmake.convert(input="hp.obo", output="hp.owl")
owlmake.sssom.convert("mappings.sssom.tsv", output="m.owl")
(owlmake.chain().merge(input="edit.owl").reason(reasoner="elk").reduce()
    .convert(output="release.owl").run())
```

The tabular surfaces interoperate with **pandas and polars**: a SSSOM
`MappingSet` round-trips with a DataFrame, SPARQL results come back as records,
and ROBOT `template` / DOSDP accept a DataFrame as their data table.

```python
from owlmake import MappingSet, to_pandas, mapping_set_from_dataframe
df = to_pandas(MappingSet.parse(open("mappings.sssom.tsv").read()))   # or to_polars
ont.template(template_df)                       # pandas/polars DataFrame, or TSV
generated = owlmake.dosdp(pattern_yaml, data_df)

# Reason over the ontology and get the SPARQL result back as a DataFrame —
# inferred axioms included, the ontology left unchanged:
df = ont.query_dataframe("SELECT ?s ?o WHERE { ?s rdfs:subClassOf ?o }",
                         reasoner="elk", backend="pandas")   # or "polars"

# Or a Protégé-style DL query — a Manchester-syntax class expression answered by
# the reasoner — straight to a DataFrame:
df = ont.dl_query_dataframe("part_of some 'brain'", "descendants", reasoner="elk")
```

JavaScript / WebAssembly ([`crates/owlmake-wasm`](crates/owlmake-wasm),
wasm-bindgen — runs in Node and the browser):

```js
import { Ontology } from "owlmake";

const ont = Ontology.parse(bytes, "ofn");
ont.addAxioms("SubClassOf(:A :B)");
ont.reason("elk");
const out = ont.serialize("ofn");       // Uint8Array
```
