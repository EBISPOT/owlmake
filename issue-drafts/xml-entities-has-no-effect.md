# `--xml-entities` changes nothing in the RDF/XML owlmake writes

Suggested priority: low

## What happens

With `--xml-entities`, ROBOT 1.9.11 starts an RDF/XML file with a list of short names for namespaces (`<!DOCTYPE rdf:RDF [ <!ENTITY owl "http://www.w3.org/2002/07/owl#" > … ]>`) and uses them (`&owl;Class`) in the file. owlmake accepts the option and writes the file as if it were not there. It says nothing about it.

In a recipe, `robot --xml-entities convert …` is ignored in the same way. After the name of the command the option stops the build instead, which the draft on common options in a recipe covers.

## What should happen

The file should be the one ROBOT writes. Until then the option should be refused by name and not ignored.

## Who is affected

A repository that publishes RDF/XML with entities. The ontology means the same without them, so only the bytes of the file differ.

## How to reproduce

```
robot --xml-entities convert -i edit.ofn -o out.owl
```

over any small ontology, with ROBOT and with owlmake, and compare the first lines of `out.owl`.
