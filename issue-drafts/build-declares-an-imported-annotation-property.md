# A build declares an annotation property that ROBOT leaves to an import, so a target differs from the same command run by hand

Suggested priority: medium

## What happens

An ontology uses an annotation property that it does not declare. An ontology it imports names the property only in its header, the annotations of the import itself. When the build writes the ontology as RDF/XML, it adds a declaration of the property. ROBOT does not add one, and neither does owlmake when the same command is run by hand. Functional syntax comes out the same.

The build puts the imports together in one model (`load_closure` in `src/build/mod.rs`), and an import's header is left out of that model. So the writer does not see that an import has the property. Where the import uses the property on one of its terms, the file is the same as ROBOT's.

## What should happen

The build writes what ROBOT writes, and what `om` writes for the same command: no declaration of a property that an import already has.

## Who is affected

A repository that writes an ontology as RDF/XML and keeps its imports. The difference is one section of the file for each such property. Seen in the BioAssay Ontology: `bao_core.owl` and its imports each give their `dc:date` in the header, and an RDF/XML target made from `bao_core.owl` with its imports kept has 17 more lines than ROBOT's.

## How to reproduce

`r1.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(dc:=<http://purl.org/dc/elements/1.1/>)
    Ontology(<http://ex.org/r1.owl>
    Import(<http://ex.org/r1i.owl>)
    Annotation(dc:date "today")
    Declaration(Class(:A))
    )

`r1i.ofn`:

    Prefix(:=<http://ex.org/>)
    Prefix(dc:=<http://purl.org/dc/elements/1.1/>)
    Ontology(<http://ex.org/r1i.owl>
    Annotation(dc:date "yesterday")
    Declaration(Class(:B))
    )

`catalog-v001.xml`:

    <catalog prefer="public" xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
    <uri name="http://ex.org/r1i.owl" uri="r1i.ofn"/>
    </catalog>

`Makefile`:

    out.owl:
    	robot convert -i r1.ofn -o $@

Then:

    om make --plan-only --regenerate
    om make out.owl
    om convert -i r1.ofn -o by-hand.owl

`out.owl` has `<owl:AnnotationProperty rdf:about="http://purl.org/dc/elements/1.1/date"/>`. `by-hand.owl` and the file ROBOT 1.9.11 writes do not.
