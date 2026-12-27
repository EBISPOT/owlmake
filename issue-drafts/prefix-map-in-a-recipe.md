# In a build that states no ROBOT version, `export` and `export-prefixes` write other CURIEs than ROBOT 1.9.11: `FMA:7088` names another term

Suggested priority: medium

Found while fixing #893.

## What happens

A recipe's `export` names terms with the prefix map of ROBOT 1.9.10 where the plan states no version to write as. The same line typed by hand uses the map of 1.9.11. They differ on FMA, CHEMINF and EMRO, so one ID stands for two terms:

| IRI | ROBOT 1.9.11, and owlmake by hand | owlmake in a recipe |
|---|---|---|
| `http://purl.obolibrary.org/obo/FMA_7088` | `obo:FMA_7088` | `FMA:7088` |
| `http://purl.org/sig/ont/fma/7088` | `FMA:7088` | the whole IRI |
| `http://semanticscience.org/resource/CHEMINF_000001` | `CHEMINF:000001` | the whole IRI |

`robot export-prefixes > out.json` differs in the same way. The same map is used for `report` and for the terms a command is given, which were not compared.

The cause is in `src/build/mod.rs`: `set_emulation` takes `CURRENT_ROBOT`, which is 1.9.10, for a plan that states no version. A run with no plan takes the newest map.

## What should happen

A recipe writes what the line writes by hand, as ROBOT 1.9.11 does.

## Who is affected

A repository whose plan states neither `emulate_robot_version` nor `emulate_odk_version`, such as one with a Makefile of its own, where it names FMA, CHEMINF or EMRO terms. Nothing says the output is different. No real repository was checked.

## How to reproduce

Save as `e.ofn`:

```
Prefix(:=<http://example.org/>)
Ontology(<http://example.org/e>
Declaration(Class(<http://purl.org/sig/ont/fma/7088>))
Declaration(Class(<http://purl.obolibrary.org/obo/FMA_7088>))
Declaration(Class(<http://semanticscience.org/resource/CHEMINF_000001>))
)
```

and as `Makefile`:

```
ROBOT=robot
e.csv: e.ofn
	$(ROBOT) export -i $< --header "ID" --export $@
```

Then compare `make e.csv` and `om make e.csv`.
