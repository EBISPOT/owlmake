# After `reason --create-new-ontology true`, `query --use-graphs true` still finds what the imports say

Suggested priority: low

## What happens

`reason --create-new-ontology true` makes a new ontology for which ROBOT loads no imports. Run by hand, owlmake's `query --use-graphs true` after it still returns the labels of the imports. ROBOT returns nothing. In a recipe owlmake is right. `--create-new-ontology-with-annotations true` does the same.

#784 lists three other differences after this option. The fix for #703 gives the result of `filter` a mark for exactly this state (`Model::imports_unread`), which may serve here too.

## What should happen

The query finds what the new ontology says and nothing of its imports.

## Who is affected

Someone who runs such a chain by hand or from a script. Found while fixing #703.

## How to reproduce

Compared with ROBOT 1.9.11. With an `edit.ofn` that imports an ontology in which a class has a label, and a catalog that finds it:

    om reason -i edit.ofn --create-new-ontology true query --use-graphs true --query labels.rq out.csv

`labels.rq`:

```
SELECT ?l WHERE { ?s <http://www.w3.org/2000/01/rdf-schema#label> ?l }
```

owlmake writes the imported label to `out.csv`, ROBOT does not.
