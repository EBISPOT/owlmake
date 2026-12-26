# After a `merge` that keeps the imports, JSON holds an imported ontology twice

Suggested priority: low

## What happens

When a command comes before `merge --collapse-import-closure false` in a chain run by hand, the OBO Graphs JSON written at the end has the graph of the imported ontology twice. ROBOT writes it once. Without the command before `merge` it is written once, and in a recipe it is right.

## What should happen

One graph for each ontology.

## Who is affected

Someone who writes JSON from such a chain by hand or from a script: a reader that adds the graphs up counts the import twice. Found while fixing #703.

## How to reproduce

Compared with ROBOT 1.9.11. `root.ofn` imports `http://x.org/imp.owl`, which `catalog-v001.xml` finds in a file, and `other.ofn` is any second ontology:

    om annotate -i root.ofn -a rdfs:comment x merge -i other.ofn --collapse-import-closure false convert -o out.json

`graphs` in `out.json` has `http://x.org/imp.owl` twice, then `http://x.org/root.owl`. ROBOT has each once.
