The JSON files of `ontology-release-runner` still shorten definitions and lose parents, and `om convert` reads only part of a JSON file without saying so

Found while fixing #1242, which mends the JSON files `om convert` writes. These two places are left.

## What happens

**1. `om ontology-release-runner` writes a wrong definition into its JSON files.** Over

```
EquivalentClasses(:X_1 ObjectIntersectionOf(:X_2 ObjectSomeValuesFrom(:R_1 ObjectIntersectionOf(:X_3 :X_4))))
SubClassOf(:X_4 ObjectIntersectionOf(:X_2 :X_3))
```

`om ontology-release-runner --allow-overwrite --no-reasoner --asserted --outdir out x.ofn` writes `out/x.json` with the definition `"genusIds": [X_2], "restrictions": [null]`. A program that reads it takes X_1 for the same as X_2, or stops at the `null`. That X_4 is below X_2 and X_3 is not in the file at all, and nothing is said of either. Where an axiom fits no graph, the whole file is empty; there the command does print a line.

The code is a writer of its own, `src/cmd/release_runner/graph.rs`, beside the one `om convert` uses.

**2. `om convert -i x.json` reads the names, the labels, the text definitions and the edges of a JSON file, and nothing else.** Synonyms, cross-references, comments, `deprecated`, logical definitions, domains and ranges, property chains and what annotates an edge are gone from the result, and the command ends well without a word. A JSON file written by `om convert` and read back is therefore a much smaller ontology.

## What should happen

1. The release runner writes the JSON `om convert` writes: a definition whole or not at all, an edge for each parent, and a message for what is left out. The tool's own file stays for a build that emulates an ODK release, as an entry of `src/emulation/list.rs`.
2. `om convert` reads everything a JSON file states, or names what it does not read.

## Who is affected

1. Repositories that release with OWLTools' release runner and publish its JSON. The fault is OWLTools' own, so those files are wrong today as well.
2. Anyone who gives owlmake a JSON file. ROBOT 1.9.11 refuses such a file, so no build that ran with ROBOT does it.

Suggested priority: medium

Compared with: the `ontology-release-runner` of `obolibrary/odkfull:v1.7`, whose `x.json` for the example is the same byte for byte as owlmake's; ROBOT 1.9.11 of the same image for point 2.
