# `--input-format obo` reads a file that is not OBO, where ROBOT refuses it

Suggested priority: low

Found while fixing #893.

## What happens

`convert --input-format obo` of a file in functional syntax succeeds. Each line becomes an annotation of the ontology under a made-up property, and no class or axiom of the file is read:

```
Annotation(<http://www.geneontology.org/formats/oboInOwl#Declaration%28Class%28%3Chttp> "//example.org/A>))")
```

## What should happen

ROBOT 1.9.11 fails:

```
INVALID ONTOLOGY FILE FORMAT ERROR Could not load a valid ontology using 'obo' format from file: text.txt
```

The other formats are refused as they should be: `ofn`, `owl`, `ttl`, `omn` and `owx` were each given a file of another format.

## Who is affected

Few: a line has to name the wrong format.

## How to reproduce

Save as `text.txt`:

```
Ontology(<http://example.org/edit.owl>
Declaration(Class(<http://example.org/A>))
)
```

```
om convert --input-format obo -i text.txt -o out.ofn
robot convert --input-format obo -i text.txt -o out.ofn
```
