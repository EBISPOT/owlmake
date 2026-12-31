# What owlmake does otherwise for an ODK release

<!-- Made from src/emulation/list.rs by `om __emulation-page`. Change the list, not this page. -->

owlmake gives the correct result. Where the tool of an ODK release gives another, owlmake gives that one
only in a build whose `owlmake.yaml` states the release:

```yaml
emulate_odk_version: 1.6.1
```

or, for a repository with a ROBOT of its own, `emulate_robot_version: 1.9.8`. `om` run by hand, and a file that
states neither, do nothing of what is listed here under what the tool does.

A **fault** is where the tool is wrong: it loses a statement, changes what the ontology says, writes a file that
is not valid for its format, or refuses a valid input. A **convention** is where neither is: an order, a layout,
the version of a vocabulary. The releases are those of the ODK whose tool does it: 1.5 has ROBOT 1.9.5, 1.5.1 and
1.5.2 have 1.9.6, 1.5.4 has 1.9.7, 1.6 has 1.9.8, 1.6.1 has 1.9.10 and 1.7 has 1.9.11. A file that states a
release before 1.6 has what is listed for 1.6 as well, but for what is listed for 1.6 alone. One that states a
release before 1.5 has what 1.5 has.

The list has 145 entries, 113 faults and 32 conventions.

## ROBOT

### Individuals in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes no frame for an individual: its type is lost, and what relates it to another is left to `owl-axioms`.
- owlmake: Writes an `[Instance]` frame for each named individual.

### Reading an OBO file with `[Instance]` frames

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Stops at the first `[Instance]` frame and keeps what stands before it.
- owlmake: Reads the frame and what follows it.

### Several definitions of one class, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the parts of all of them as those of one, and leaves out a part OBO has no line for, or what of it the line does not hold.
- owlmake: Writes one definition that OBO can state as the lines of the class, and every other in `owl-axioms`.

### The inverse of a relation, in an OBO file

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses an ontology that says a class is below `inverse R some X`, or what the range of an inverse is.
- owlmake: Writes the statement in `owl-axioms`.

### Three or more equal or disjoint relations, and the domain of a relation, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Names the first and the last of the relations, and leaves out a domain that is not a class with a name. Of three disjoint classes it writes the first two as a line, beside all of them in `owl-axioms`.
- owlmake: Writes such a statement in `owl-axioms`.

### Definitions under a `logical-definition-view-relation`, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes a definition by another relation as one by that relation, and leaves out one of another form.
- owlmake: Writes such a definition in `owl-axioms`, as the two subclass statements it consists of: a reader takes any definition for one by that relation. owlmake reads the two as the definition.

### Short names in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Shortens an address by its last part alone, so that a file has one name for two classes, or a name that reads back as another address.
- owlmake: Writes a short name only where it reads back as the address, and any other address in full. The header has an `idspace:` line for each other namespace the ontology has terms in, so that their names are short too.

### An exclamation mark in a text, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes it as it is, and a reader takes what follows it for a comment.
- owlmake: Writes it as `\!`.

### Annotations without a line of their own, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out those of anything but a class or a relation, those with an unnamed individual for their value, `owl:deprecated "false"`, and a date or an `oboInOwl:id` that is not what the line has. Writes one of a property with the name of a line, such as `oboInOwl:is_a`, as that line, which says an axiom or cannot be read. Writes one whose value is an address as a `relationship`, which says an axiom, where the property is no metadata tag to a reader.
- owlmake: Writes `is_obsolete: false`, such a date as a `property_value`, and the others in `owl-axioms`.

### Languages, addresses and annotated annotations, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes a text without its language, a text where the line has an address and an address where it has a text, and nothing of what annotates an annotation.
- owlmake: Writes the whole statement in `owl-axioms`, and the line too where a person reads the same in it. A label that is an address has none.

### What is declared and not used, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out the declaration.
- owlmake: Writes a frame with the `id` of a class, a relation or an individual, and any other declaration in `owl-axioms`.

### The file of a refused conversion to OBO

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves an empty file, which reads as an ontology that says nothing.
- owlmake: Leaves no file.

### `only` inside an `and`, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes a class below `R some X and R only Y` with `relationship: R Y`, which reads as `R some Y`.
- owlmake: Writes `relationship: R Y {all_only="true"}`.

### What `owl-axioms` says of a line, when an OBO file is read

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Passes over the annotations of the ontology there, and has a label twice that a line says and `owl-axioms` says with its language. Gives a subset without a description an empty comment.
- owlmake: Reads the annotations, and takes the statement of `owl-axioms` in the place of the line's. Gives such a subset no comment.

### Characters that break a line of an OBO file

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes them as they are: the spaces of `replaced_by: General Research Use`, a quote or a brace in a cross-reference, a carriage return, the line break of a label in a remark that names a class, a brace in a text that `owltools` writes without quotes. No reader takes the file, ROBOT included.
- owlmake: Escapes what OBO has an escape for, and writes a statement whose value is more than the word its line holds in `owl-axioms`. A carriage return, which OBO has no way to write, becomes a line break, with a warning.

### The description of a reference, read from an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Drops it where the reference stands in a list, `def: "text" [A:1 "described"]`, and leaves it out of a list it writes.
- owlmake: Reads it as the label of the reference, and writes it.

### What a relation is defined by and related to, read from an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Drops the `intersection_of`, `union_of` and `relationship` lines of a relation, and what stands behind the first name in a line of a metadata tag.
- owlmake: Reads each as an annotation by the property of its tag, since OWL has no statement for it, and writes it as the line it was.

### The parent of a metadata tag, read from an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Drops the `is_a` line of a relation that has `is_metadata_tag: true`.
- owlmake: Reads it as an annotation property below another, and writes that as the line.

### A date there is not, in the header of an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Reads `date: 32:13:2020 10:11` as 1 February 2021.
- owlmake: Refuses the file and names the date.

### An individual's relation to a class, in OBO Graphs JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out that an individual is an instance of `p some F`.
- owlmake: Writes the edge from the individual to F by p, as it does for a class.

### Annotations of a synonym or a definition, in OBO Graphs JSON

*fault: loses a statement; ODK 1.6*

- The tool: Leaves out what annotates the axiom of a synonym, a cross-reference or another property value, such as its source.
- owlmake: Writes it as the `meta` of that element.

### A definition a graph has no place for, in OBO Graphs JSON

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the definition without that part: `X = A and R some (B and C)` as `X = A`, which says that the two are the same.
- owlmake: Leaves the whole definition out, and says so.

### A class or an individual below `A and B`, in OBO Graphs JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes no edge to A or to B.
- owlmake: Writes an edge to each member of the `and`.

### Statements a graph has a place for, in OBO Graphs JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out that an annotation property or a data property is below another, the domain of a data property, a definition that is one `some`, an equivalence of two names and a definition, and the annotations of an unnamed individual.
- owlmake: Writes them, as the edges, the definitions and the property values they are.

### Annotations of a definition or a property chain, in OBO Graphs JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out what annotates the axiom of a logical definition or a chain, and the cross-references that annotate a property value.
- owlmake: Writes them as the `meta` and the `xrefs` of that entry.

### Several labels or text definitions of a term, in OBO Graphs JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Keeps the last, in whatever language it is, and loses the others.
- owlmake: Has one in no language or in English for the label, and the others among the property values.

### Unnamed individuals and inverse properties, in OBO Graphs JSON

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses an ontology that has an axiom or itself annotated with an unnamed individual, or that states the domain or the range of an inverse property.
- owlmake: Writes the individual's node id as the value, and says that it leaves the domain or the range out.

### Annotations of some axioms, in Manchester syntax

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out what annotates the definition of a datatype, a disjoint union, that two properties are inverse, and what is above an annotation property, its domain and its range.
- owlmake: Writes it, ahead of the item it annotates.

### The inverse of an inverse property, in Manchester syntax

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: States that R is the inverse of `inverse (S)` in a frame of `inverse (S)` too, which no reader of the syntax takes.
- owlmake: States it in the frame of R.

### Addresses with a space, `<` or `>` in them, in Turtle, OWL/XML and Manchester syntax

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes such an address as it is: `<http://example.org/a b>` is no Turtle, and no reader takes the file.
- owlmake: Writes `<http://example.org/a%20b>`, and says so.

### A name that is only an `rdfs:Class` or an `rdf:Property`, under `--strict`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Declares nothing for `:B a rdfs:Class`, and says nothing of it.
- owlmake: Fails, and names the statement among those that could not be parsed.

### Prefixes XML cannot declare, in RDF/XML

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Declares every prefix of the ontology, also `1n` or an `xml` of another namespace, and no XML reader takes the file.
- owlmake: Leaves such a prefix out, and makes another where a property needs one.

### Characters XML does not have, in RDF/XML and OWL/XML

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes a control character of a text as it is, and no XML reader takes the file.
- owlmake: Fails and names the character and where it stands, since no XML document can hold it.

### Property chains and transitive properties, with HermiT

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out relations that follow from a chain or a transitive property, where another property is above it, equivalent to it or its inverse. Which ones depends on the whole IRIs of the properties: of one ontology, `reason -r hermit` finds that an eyelid disease is a disease of the head when the property that says where a disease is located is `http://x/disease_location`, and not when it is `http://www.ebi.ac.uk/efo/EFO_0000784`.
- owlmake: Finds every relation that follows.

### A disjoint union of one class or of none, in functional syntax and in the `owl-axioms` of an OBO file

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes `DisjointUnion(:V :B)` and `DisjointUnion(:U )`. The syntax asks for two classes, and no reader takes the file, its own included.
- owlmake: Names the one class twice, `DisjointUnion(:V :B :B)`. States the union of none as what it says, `EquivalentClasses(:U owl:Nothing)`, and says so.

### Two expressions that are disjoint or equivalent, in Manchester syntax

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves the axiom out where neither of the two is a named class.
- owlmake: Writes it in a `DisjointClasses:` or an `EquivalentClasses:` section of its own.

### `reduce --named-classes-only true` with the `jfact` reasoner

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Removes every `SubClassOf` between two named classes, except between two that nothing can be in.
- owlmake: Removes those another way through the hierarchy says too, as it does with `hermit`.

### Numbers and dates written in two ways, in a query

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Finds `2.50` and `2.500` where a pattern asks for `2.5`, and joins two patterns by them. An `OPTIONAL` or a `MINUS` that is answered on its own, and a `VALUES` after a pattern, join a number as it is written.
- owlmake: Joins a number, a date or a boolean as it is written in every part of a query, as SPARQL does. A `FILTER` compares them by value.

### `IRI()` of a text that is no IRI, in a query

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Makes an IRI of any text, such as `http://ex/a b`, which no reader of the answer takes.
- owlmake: Makes none, so the variable stays unbound, as SPARQL has it.

### `STRLANG()` with a text that is no language tag, in a query

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the text as the tag, `"a"@x y`, which no reader of the answer takes.
- owlmake: Gives nothing.

### A solution found twice before a `SELECT DISTINCT` subquery

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Gives it once: with a class `:a` that has `:k "x"`, `?s a owl:Class { ?s :k ?k } UNION { ?s :k ?k } { SELECT DISTINCT ?n { ?m :n ?n } }` has one row for each `?n`.
- owlmake: Gives it twice, as SPARQL does: the subquery drops repeats of its own rows alone.

### Values a query of ROBOT gets wrong

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: `ROUND()` gives 9.2E18 for infinity and for any greater number, and 0 for `NaN`; `YEAR()` gives 44 for the year -44; `xsd:long(true)` is an `xsd:integer`; `SUBSTR("abc", 0)` leaves the last character out.
- owlmake: Gives the number rounded, the year with its sign, a value of the datatype that is asked for, and the text to its end.

### The flag `x` of `REGEX()` and `REPLACE()` in a query

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses the query.
- owlmake: Leaves the blanks of the pattern out.

### Classes that are below each other, in `reason`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Removes the axioms that put two classes below each other as redundant, also where no other axiom says that the two are equal.
- owlmake: Keeps them, unless an axiom states the two equal.

### The parents of a class that is below itself or equal to another, in `reduce`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Removes a parent that a class has as well as the class it is equal to, from both, and every other parent of a class that is stated to be below itself. With `--named-classes-only` it removes what puts two classes below each other.
- owlmake: Keeps them, unless another parent of the class is below them, or an axiom states the two equal.

### `max` in `relax`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: States that a class defined by `R max 1 X` is below `R some X`, though it may have none.
- owlmake: States nothing for it.

### A class defined by itself, in `relax`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: States that a class defined as `C and R some X` under its own name C is below itself.
- owlmake: States what the rest of the definition says, `R some X`.

### Relations in a MIREOT module of a branch

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Goes up from the object property of `--branch-from-term` in place of down, and states each relation it comes to as below the one it came from.
- owlmake: Brings the relations that are below it, each below those the ontology has it below.

### The labels of a MIREOT module with `--intermediates none`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Annotates the term next to the last of a branch, which the module does not hold, in place of the last. It does so of the term next to an upper term too.
- owlmake: Annotates the terms the module holds.

### `materialize --create-new-ontology true`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the input as it was, and nothing of what it materialized.
- owlmake: Writes an ontology that holds what it materialized, and nothing else.

### `reason --annotate-inferred-axioms true` with axioms other than subclass axioms

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses to mark an inferred type, an equivalence or a relation of an individual as inferred, and writes nothing.
- owlmake: Marks each axiom it infers.

### What an axiom is annotated with before `annotate --axiom-annotation`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Puts the new annotation in the place of every other, so that of several new ones the last is left.
- owlmake: Adds each to those the axiom has.

### The axioms `annotate --axiom-annotation` takes

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses an ontology that has any axiom but subclass axioms, such as the declaration of a class.
- owlmake: Annotates every axiom.

### The values of `annotate --axiom-annotation`

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Asks for three, and reads those of all the options together as pairs of a property and a value. A single annotation cannot be given.
- owlmake: Asks for two, a property and a value, and takes a third as well.

### An address that holds a base twice, in `rename --prefix-mappings`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Puts the new base in the place of the old one wherever the address has it.
- owlmake: Puts it at the start of the address, and leaves the rest.

### A term replaced by one that is obsolete itself, in `repair`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Has the obsolete replacement used in the place of the term.
- owlmake: Goes on to what replaces that one, until a term is not obsolete. Where there is none, it says so and leaves the term where it is used.

### Prefixes after `query --update`

*convention; ODK 1.6*

- The tool: Writes only the prefixes a name of the updated ontology uses.
- owlmake: Keeps the prefixes of the document.

### The layout of a Markdown or an HTML diff

*convention; ODK 1.5, 1.5.1 to 1.5.4*

- The tool: Lists the changes of a frame by the kind of their axioms alone.
- owlmake: Lists them by the axioms as they are written.

### The built-in prefix map of ROBOT 1.9.5

*convention; ODK 1.5*

- The tool: Shortens and expands CURIEs by the map ROBOT 1.9.5 has, without `AfPO`, `GALLONT`, `OCCO` and `SLSO`.
- owlmake: Uses the map of ROBOT 1.9.11.

### The built-in prefix map of ROBOT 1.9.6 and 1.9.7

*convention; ODK 1.5.1 to 1.5.4*

- The tool: Shortens and expands CURIEs by the map ROBOT 1.9.6 and 1.9.7 have, without `BMONT`.
- owlmake: Uses the map of ROBOT 1.9.11.

### The built-in prefix map of ROBOT 1.9.8

*convention; ODK 1.6 alone*

- The tool: Shortens and expands CURIEs by the map ROBOT 1.9.8 has.
- owlmake: Uses the map of ROBOT 1.9.11.

### The built-in prefix map of ROBOT 1.9.9 and 1.9.10

*convention; ODK 1.6.1*

- The tool: Shortens and expands CURIEs by the map ROBOT 1.9.9 and 1.9.10 have, where `CHEMINF`, `FMA`, `MAMO` and `SWO` are OBO namespaces.
- owlmake: Uses the map of ROBOT 1.9.11.

### The order of what a set holds, such as the qualifiers of an OBO clause

*convention; ODK 1.6, 1.6.1*

- The tool: Runs on Java 11, which makes the copy of a hash set with room for one more, so 12, 24 or 48 members come in another order.
- owlmake: Has the order of Java 21, on which ODK 1.7 runs.

## The plugins of ROBOT

### IDs `kgcl:mint` takes for free

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Gives a new term an ID that a term of an imported ontology has.
- owlmake: Leaves out the IDs of the imports.

### Replacing an annotation property with `odk:obsolete-replace`

*fault: loses a statement; ODK 1.6.1, 1.7*

- The tool: Leaves what is annotated with the obsolete property as it is.
- owlmake: Has the replacement there.

### `term replaced by` as `odk:obsolete-replace` writes it

*fault: changes what is said; ODK 1.6.1, 1.7*

- The tool: Names the replacement by a text, the last part of its IRI.
- owlmake: Names it by its IRI.

### Labels of imported terms in a KGCL change

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses a change that names a term by a label only an import gives it.
- owlmake: Finds the term.

### Annotations of the axioms `uberon:merge-species` moves

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Drops what annotates an axiom of a species' class, such as its source, when it states the axiom of the class for all species. A label it adds the species to loses its language too.
- owlmake: Keeps them.

### The `oboInOwl:id` of a class, in `uberon:merge-equivalent-sets` and `owltools --merge-equivalence-sets`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Removes that of every class, merged or not.
- owlmake: Removes that of a class that another one takes the place of.

### A phenotype that is equal to two `has part` expressions, in `upheno:extract-upheno-relations`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: States the relations that follow from one of them.
- owlmake: States those of both.

### Terms of an import in `kgcl:apply` and `kgcl:store`

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Knows none of them, and rejects a change that names one: a synonym of it, an edge from it or by it, and since ODK 1.7 an edge to it. The command ends well.
- owlmake: Makes the change. What an import itself says stays.

### `create edge` to a class there is not, in `kgcl:apply`

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Makes the edge, so that a misspelt address is a new class of the ontology.
- owlmake: Rejects the change and names the class.

### Annotations whose value is a term that `kgcl:apply` deletes

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves them, so they name a term there is not.
- owlmake: Removes them with the term.

### Removing a definition or a synonym that a term has several times

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Removes one of those in no language, and leaves the others.
- owlmake: Removes every one the change is about.

## OWLTools

### `only` in an OBO file of `owltools` or `ontology-release-runner`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes a class below `R only X` as `relationship: R X`, which reads as `R some X`.
- owlmake: Writes `relationship: R X {all_only="true"}`.

### An `owl:`, `rdf:`, `rdfs:` or `xsd:` id in an OBO file that `owltools` or `ontology-release-runner` reads

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Reads `rdfs:seeAlso` as `http://purl.obolibrary.org/obo/rdfs_seeAlso`, a property of its own, and `owl:Thing` as a class.
- owlmake: Reads the property and the class these are.

### The `idspace:` lines of an OBO file that `owltools` or `ontology-release-runner` reads

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Reads `EFO:1` as `http://purl.obolibrary.org/obo/EFO_1`, whatever the file says that `EFO` stands for.
- owlmake: Reads it as the address the file says.

### What annotates a statement that individuals are different, in RDF/XML and Turtle of `owltools`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves the annotations out.
- owlmake: Writes them.

### What annotates a statement that three individuals or more are the same, in RDF/XML and Turtle of `owltools`

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes one annotation block that names every two of them at once, which no reader takes for an annotation of the statement.
- owlmake: Writes a block for each two.

### What annotates an annotation of the ontology, in RDF/XML and Turtle of `owltools`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves it out.
- owlmake: Writes it.

### The comments and definitions of a class `--obsolete-replace` obsoletes

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Removes them.
- owlmake: Leaves them with the class.

### What the ontology says of a class and its replacement together, after `--obsolete-replace`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Says it of the replacement alone, which is then below itself.
- owlmake: Leaves it out.

### What `--obsolete-replace` states as `term replaced by`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: The id of the replacement, as a text.
- owlmake: Its address.

### How the classes of a subset are related, in `ontology-release-runner`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves a class below nothing where the classes it is below are below each other, and writes `R some X` for `R only X` and for `R max 1 X`.
- owlmake: Writes the class below each of them, `R only X` as it is, and nothing for `R max 1 X`, as `--extract-ontology-subset` does.

### A class whose parent is of another ontology, in the `simple` file of `ontology-release-runner`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves it below nothing, though that parent is below a class of the ontology.
- owlmake: Writes it below that class, and relates it as the subsets do.

### Individuals that are the same or different, in Manchester syntax of `owltools`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out what annotates that two are the same or different, and states that three are the same as three statements about two.
- owlmake: Writes each statement as it is, with its annotations.

## SSSOM-Java (`sssom-cli` and the `sssom:` commands of ROBOT)

### `sssom:inject --direct` with a mapping of `owl:equivalentClass`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: States the object equivalent to itself, which says nothing: only the declaration of the object is left.
- owlmake: States the subject and the object equivalent.

### A variable a rule of `sssom-cli` sets

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Does not know the variable without a `set_var()` ahead of the rules: `%{V}` stands for nothing, also for the mappings the rule gives it a value for.
- owlmake: Fills in the value the rule gives it.

### A value a slot cannot have, filled in from a mapping

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Empties the slot: `assign("mapping_date", "%{subject_label}")` takes the date away where the label is none.
- owlmake: Leaves the value that was there.

### An item with a `|` in a list of a mapping set

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Writes the `|` as it is, so that the item reads back as two.
- owlmake: Writes it as `\|`, and reads that as part of the item.

### The match type `Logical` of an early mapping set

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Reads it as `semapv:LogicalMatching`, a justification there is not.
- owlmake: Reads it as `semapv:LogicalReasoning`.

### Taking a number off a mapping

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Leaves a confidence as it is where a rule assigns it an empty value.
- owlmake: Takes it off the mapping.

### A placeholder no mapping has a value for

*fault: changes what is said; ODK 1.6*

- The tool: Writes the placeholder itself, `%{name}`, into the text.
- owlmake: Writes nothing in its place.

### The ontology made of a mapping set

*fault: loses a statement; ODK 1.6*

- The tool: Leaves it without the identifier of the set and without what the set says of itself.
- owlmake: Gives it the identifier for its IRI, and annotates it.

### The kind of the two sides of a mapping

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Takes each side for a class, also where the set says it is a property.
- owlmake: Takes it for what the set says it is, and for a class where it says nothing.

### A key that the header of a mapping set states twice

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Takes the last of its values, the address of a prefix among them, and says nothing of the others.
- owlmake: Refuses the set and names the key.

### The rules and the slots SSSOM-Java has in ODK 1.6

*convention; ODK 1.6*

- The tool: Knows the slots, functions and arguments of its version: `check_subject_existence()`, `%{subject_curie}` and a third argument of `set_var()`, and no `%{serial}`, `%{hash}` or `record_id`. It annotates an axiom with the slots' own names, and orders mappings by the values alone.
- owlmake: Knows those of SSSOM-Java 1.13.5.

### The options, rules and formats SSSOM-Java has up to ODK 1.6.1

*convention; ODK 1.6, 1.6.1*

- The tool: Knows the options, functions, slots and formats of its version: `edit()`, the long `%{hash}`, a quoted `sssom_version`, and no compressed file, `confidence()` filter or `review_date`. It knows the inverse of fewer predicates.
- owlmake: Knows those of SSSOM-Java 1.13.5.

## sssom

### A key that the header of a mapping set states twice, in the `sssom` commands

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Takes the last of its values, the address of a prefix among them, and says nothing of the others.
- owlmake: Refuses the set and names the key.

### A mapping with the modifier `Not`, in the OWL output of `sssom`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: States what the mapping denies as an axiom of the ontology, like any other mapping.
- owlmake: Makes no axiom of it. The mapping is an annotation of the ontology, with its modifier.

### A mapping with the modifier `Not`, in a concept map and in OntoPortal JSON

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes it without the modifier, so that it says the opposite.
- owlmake: Writes the modifier as a `modifierExtension` of the concept map. OntoPortal JSON has no way to say it, so owlmake refuses the set and names the mapping.

### A mapping with the modifier `Not`, in `sssom dedupe` and `sssom merge -R true`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Takes it for a repetition of the same mapping without the modifier, and drops the one of the two that has the lower confidence or the weaker predicate.
- owlmake: Keeps both. A denied mapping repeats one that denies the same.

### The words `NA`, `None`, `null` and `nan` in a mapping set, in the `sssom` commands

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Reads a cell that holds one of 18 such words as an empty one, so a label `None` is lost.
- owlmake: Reads the word. In a column of numbers it is no number, and the cell is empty.

### The licence of the sets `sssom merge` puts together

*fault: loses a statement; ODK 1.6.1, 1.7*

- The tool: Writes that the licence is unspecified, also where all the sets have the same.
- owlmake: Writes the licence all the sets have. Where they have several, each mapping has the one of its set.

### A mapping with no confidence, in Turtle

*fault: changes what is said; ODK 1.6.1*

- The tool: Says that its confidence is `NaN` where another mapping of the set has one.
- owlmake: Says nothing of it.

### A confidence of zero, in SSSOM JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves a number out of a mapping where it is zero, its confidence or its similarity.
- owlmake: Writes it.

### Terms with no label and predicates FHIR has no code for, in a concept map

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes an empty `display` for such a term, and the predicate itself as the `equivalence`. FHIR allows neither.
- owlmake: Leaves the `display` out, and writes `equivalent` for `owl:equivalentClass` and `relatedto` for any other.

### The date and the creators of a mapping, in OntoPortal JSON

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Gives a mapping the date of its set for its own, and writes a comma between every two letters of the creators it has itself.
- owlmake: Gives it its own date and creators.

### A source a set states for all its mappings, in OntoPortal JSON

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves it out.
- owlmake: Writes it with each mapping.

### The version of the SSSOM schema in ODK 1.6

*convention; ODK 1.6*

- The tool: Reads and writes a set by the first version of the schema: its slots and its nine justifications, `pav:authoredOn` for a mapping's date, and an address as a text.
- owlmake: Uses the version ODK 1.7 has.

### The version of the SSSOM schema up to ODK 1.6.1

*convention; ODK 1.6, 1.6.1*

- The tool: Has no `review_date` and no `reviewer_agreement`.
- owlmake: Uses the version ODK 1.7 has.

### The prefix map of ODK 1.6

*convention; ODK 1.6*

- The tool: Shortens and expands CURIEs by the extended prefix map of its image.
- owlmake: Uses the maps of ODK 1.7.

### The prefix maps of ODK 1.6.1

*convention; ODK 1.6.1*

- The tool: Shortens and expands CURIEs by the extended prefix map of its image, and `sssom parse` by the one it holds itself.
- owlmake: Uses the maps of ODK 1.7.

### Characters outside ASCII in the header of a set

*convention; ODK 1.6, 1.6.1*

- The tool: Writes each as its YAML escape.
- owlmake: Writes it as it is.

### What all the mappings of a set have alike

*convention; ODK 1.6*

- The tool: Leaves a value in the header or in the column it was given in, and a merged set does not name the sets it is made of.
- owlmake: Says of each mapping what the header says of all, and lifts what every mapping says into the header.

### Turning a mapping of `rdfs:subClassOf` round

*convention; ODK 1.6, 1.6.1*

- The tool: Turns it into one of `sssom:superClassOf`.
- owlmake: Has no inverse for it.

### Mappings turned round in an ontology made of a set

*convention; ODK 1.6, 1.6.1*

- The tool: Turns those of `sssom:superClassOf` alone.
- owlmake: Turns every mapping `sssom invert` turns.

### The order `sssom parse` has the mappings of an ontology in, in ODK 1.6

*convention; ODK 1.6*

- The tool: Orders them by a hash over the 46 slots a mapping has there.
- owlmake: Orders them by a hash over the 52 slots a mapping has in ODK 1.7.

### The order `sssom parse` has the mappings of an ontology in, in ODK 1.6.1

*convention; ODK 1.6.1*

- The tool: Orders them by a hash over the 49 slots a mapping has there.
- owlmake: Orders them by a hash over the 52 slots a mapping has in ODK 1.7.

## dosdp-tools

### `permutations` in a pattern

*fault: loses a statement; ODK 1.6, 1.6.1*

- The tool: Reads them and makes no annotation of them.
- owlmake: Makes the annotations they state.

### Data variables in the logical text of a pattern

*fault: loses a statement; ODK 1.6, 1.6.1*

- The tool: Quotes the value of a data variable in logical text as if it were a name, and leaves the axiom out without a word.
- owlmake: Fills it in as it is, and takes one that is an IRI for the value of an annotation.

### Texts in an ontology made from a pattern

*convention; ODK 1.6, 1.6.1*

- The tool: Writes `^^xsd:string` behind each.
- owlmake: Leaves the datatype out, as functional syntax may.

## KGX

### Several relations between the same two terms in `kgx transform`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes one edge for all that have one predicate, which is `biolink:related_to` for every relation the Biolink model does not have. It has the relation of the last.
- owlmake: Writes an edge for each.

### A backslash and a quotation mark in a text, in `kgx transform`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Drops both wherever they stand together.
- owlmake: Writes the text as it is.

### Annotations of an edge in `kgx transform`

*convention; ODK 1.6, 1.6.1*

- The tool: Writes all of them in one cell, `meta`, as the graph has them.
- owlmake: Writes a column for each.

### The maps of KGX up to ODK 1.6.1

*convention; ODK 1.6, 1.6.1*

- The tool: Takes prefixes, predicates and categories from the maps of its version.
- owlmake: Takes them from those of ODK 1.7, and a prefix from the longest namespace that fits.

### The columns of synonyms in `kgx transform`

*convention; ODK 1.6*

- The tool: Names them `exact_synonyms`, `broad_synonyms` and so on, after the other columns.
- owlmake: Names them `exact_synonym`, `broad_synonym` and so on, and has them lead.

## babelon

### The words `NA`, `None`, `null` and `nan` in a table of translations, in `babelon`

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Reads a cell that holds one of 18 such words as an empty one, so that a label `None` loses its translation.
- owlmake: Reads the word, but in a column that holds no free text, and as the translation of a row whose status is `NOT_TRANSLATED`.

### Rows that stand twice in `babelon merge`

*convention; ODK 1.6*

- The tool: Writes a row as often as its tables have it.
- owlmake: Writes it once.

## OAK (`runoak`)

### How many terms the object of a relation is mapped to, in `runoak diff-via-mappings`

*fault: changes what is said; ODK 1.6, 1.7*

- The tool: Says it of the object by the count of the terms the subject is mapped to, and of the first comparison of a relation not at all.
- owlmake: Counts the terms the object is mapped to.

### The mappings `runoak statistics` counts by predicate

*fault: loses a statement; ODK 1.6, 1.7*

- The tool: Counts those to a text alone, so a `skos:exactMatch` to a term counts as none.
- owlmake: Counts those to a term as well.

### The user in `runoak statistics`

*convention; ODK 1.6, 1.7*

- The tool: Writes `acted_on_behalf_of: root`, the user of the ODK's image.
- owlmake: Names no user, so the report is the same whoever runs it.

## relation-graph, which `semsql` runs too

### What a range, an `only` or an at-most restriction leads to

*fault: loses a statement; ODK 1.6*

- The tool: Passes over the range of a property, and over an axiom with an `only` or an at-most restriction in it, so the relations that follow from them are missing.
- owlmake: Reads them.

## Jena's `arq`

### Values `arq` makes that are none

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: `STRLANG()` writes any text as a language tag; a year and a duration give `"2021"^^xsd:dateTime`; `xsd:positiveInteger(false)` is `"0"^^xsd:positiveInteger`.
- owlmake: Gives nothing.

### Values `arq` gets wrong

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: `xsd:boolean()` of `NaN` is true, `ROUND(1e300)` is 9.2E18, the greatest integer of 64 bits, and `SUBSTR("abc", 0)` leaves the last character out.
- owlmake: `NaN` is false, a number is rounded whatever its size, and a text goes to its end.

### `ROUND()` of infinity in `arq`

*fault: changes what is said; ODK 1.6, 1.6.1*

- The tool: Gives 9.2E18, and 0 for `NaN`.
- owlmake: Gives infinity, and `NaN`.

### The flag `x` of `REGEX()` and `REPLACE()` in `arq`

*fault: refuses a valid input; ODK 1.6, 1.6.1*

- The tool: Refuses the query.
- owlmake: Leaves the blanks of the pattern out.

### A `#` under the flag `x` in `arq`

*fault: changes what is said; ODK 1.7*

- The tool: Takes a `#` in the pattern, and all that follows it, for a comment, and a blank between `[` and `]` for nothing.
- owlmake: Looks for the `#`, and for the blank.

### The answers of `arq`

*convention; ODK 1.6, 1.6.1*

- The tool: Orders rows that nothing sorts, and the subjects of a graph, by the hashes of Jena 4.9.0, and a token or a name as a string. A graph opens with `@prefix`, a count is `Count = 4` and an `ASK` answers `Ask => Yes`. A duration is not divided, and a date is added to a duration as a duration is to a date. `IRI()` gives nothing for `http:` without a host, and `STRLANG()` keeps a tag as it is written.
- owlmake: Does as Jena 6.2.0, which ODK 1.7 has: it orders them by its hashes, a graph opens with `PREFIX`, a count is `4` and an `ASK` answers `yes`. A duration is divided, and is added to a date from the right alone. `IRI()` gives `http:`, and a tag is spelled as it usually is.

## tsvalid

### Where `tsvalid` writes what it finds

*convention; ODK 1.5, 1.5.1 to 1.5.4*

- The tool: Writes it to standard output.
- owlmake: Writes it to standard error.

## GNU Make

### The environment of a `$(shell …)`

*convention; ODK 1.7*

- The tool: Gives it that of the recipe: what the build exports and what the command line assigns.
- owlmake: Gives it the environment the run was started with.

### Files that appear while a build runs

*convention; ODK 1.7*

- The tool: Finds a file in a folder it has read already.
- owlmake: Reads each folder once and goes by what it found there.

### `MAKEOVERRIDES` in the environment of a recipe

*convention; ODK 1.7*

- The tool: Leaves it out.
- owlmake: Has it there.

### A file on the way to others that was there before the run

*convention; ODK 1.7*

- The tool: Keeps it where the run did not make it.
- owlmake: Removes it where the run came to it behind another file on the way.

## Java

### Numbers with a point that a tool in Java works out

*convention; ODK 1.6, 1.6.1*

- The tool: Prints a digit more than the number needs now and then, as Java 11 does: `9.2233720368547748E18`.
- owlmake: Prints the fewest digits that read back as the number, as Java does from release 19 on: `9.223372036854775E18`.
