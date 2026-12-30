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

The list has 94 entries, 64 faults and 30 conventions.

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

- The tool: Writes the `intersection_of` lines of all of them in one frame, which read as one definition with every part of each. It does the same with several `union_of`.
- owlmake: Writes one of them as lines and the others in `owl-axioms`.

### A definition OBO has no lines for, beside another of the class

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the parts of it that have a line, such as its parent class, among the lines of the other definition.
- owlmake: Writes it whole in `owl-axioms`, and nothing of it as a line.

### A class or a range stated by the inverse of a relation, in an OBO file

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses the whole ontology for `SubClassOf(A inverse(R) some B)` and for the range of an inverse.
- owlmake: Writes the statement in `owl-axioms`.

### Three or more relations that are equivalent or disjoint, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the first and the last of them and loses the others. Of three or more disjoint classes it writes the first two as a line, beside all of them in `owl-axioms`.
- owlmake: Writes the statement in `owl-axioms` alone.

### A domain that is no named class, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves it out.
- owlmake: Writes it in `owl-axioms`, as it does a range of that kind.

### Definitions beside `logical-definition-view-relation`, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Takes every definition for one by that relation: it leaves out one that is no `R some X`, and writes one by another relation without the relation, so that it reads as one by this.
- owlmake: Writes the lines of a definition by that relation, and any other in `owl-axioms` as the two subclass axioms it is made of, which it reads as the definition.

### Short names that stand for another address, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes `http://a.org/x#foo` and `http://b.org/y#foo` both as `foo`, one term with the parents of both, and `foo` reads as a name of the ontology's own. A class, a relation, a subset, a value and the ontology itself are named so.
- owlmake: Writes a name the reader takes for the address, and the address in full where there is none.

### A relation known by its shorthand alone, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes `id: part_of` for a relation that states no cross-reference to its address, which the file then has nowhere.
- owlmake: Names the relation by its address, and by the shorthand only where a cross-reference says what that stands for.

### `rdfs:seeAlso` in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes `seeAlso`, which reads as a property of the ontology's own or of oboInOwl.
- owlmake: Writes `rdfs:seeAlso`.

### An exclamation mark in a text, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes it as it is in a comment, a name and any other unquoted value, where it starts a remark: a reader drops the rest.
- owlmake: Writes it as `\!`.

### What is said of a thing that has no frame, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out the annotations of data properties, datatypes, annotation properties, unnamed individuals and addresses that are no entity, their labels too.
- owlmake: Writes them in `owl-axioms`.

### An annotation whose value is an unnamed individual, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves it out.
- owlmake: Writes it in `owl-axioms`.

### An annotation of an annotation of a statement, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves it out.
- owlmake: Writes the line, and the statement in full in `owl-axioms`, which owlmake reads in the place of what the line says.

### The language of a text, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the text of a name, a definition, a synonym or another value without its language.
- owlmake: Writes the line, and the statement in full in `owl-axioms`, which owlmake reads in the place of what the line says.

### A name or a synonym that is an address, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the address as a text, and a text as an address where a line holds addresses.
- owlmake: Writes the line, and the statement in full in `owl-axioms`, which owlmake reads in the place of what the line says.

### Values a line cannot have, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out `owl:deprecated false`, a `date` that is none, an `oboInOwl:id` other than the frame's, the datatype of a value whose line is a text, a relation below `owl:topObjectProperty`, and one of two statements that come to one line.
- owlmake: Writes `is_obsolete: false`, and the others in `owl-axioms`.

### What is only declared, in an OBO file

*fault: loses a statement; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves out a class, a relation or any other entity that nothing is said of.
- owlmake: Writes a frame with its `id`, and in `owl-axioms` the declaration of what has no frame.

### Characters that break a line of an OBO file

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes them as they are: the spaces of `replaced_by: General Research Use`, a quote or a brace in a cross-reference, a carriage return, the line break of a label in a remark that names a class, a brace in a text that `owltools` writes without quotes. No reader takes the file, ROBOT included.
- owlmake: Escapes what OBO has an escape for, and writes a statement whose value is more than the word its line holds in `owl-axioms`. A carriage return, which OBO has no way to write, becomes a line break, with a warning.

### A subset or a synonym type without a description, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Reads the empty description its line has to have, `subsetdef: slim ""`, as a comment or a label with no text.
- owlmake: Reads it as no description.

### An ontology that cannot be written as OBO

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Fails, for a class with two names for example, and leaves an empty file, which reads as an ontology that says nothing.
- owlmake: Fails and leaves no file.

### `only` inside an `and`, in an OBO file

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes `R some X and R only Y` as two plain lines, `relationship: R X` and `relationship: R Y`, and the second reads as `R some Y`.
- owlmake: Writes a line for each part with what that part says, `relationship: R Y {all_only="true"}` for the second.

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

### Prefixes XML cannot declare, in RDF/XML

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Declares every prefix of the ontology, also `1n` or an `xml` of another namespace, and no XML reader takes the file.
- owlmake: Leaves such a prefix out, and makes another where a property needs one.

### Characters XML does not have, in RDF/XML and OWL/XML

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes a control character of a text as it is, and no XML reader takes the file.
- owlmake: Fails and names the character and where it stands, since no XML document can hold it.

### `IRI()` of a text that is no IRI, in a query

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Makes an IRI of any text, such as `http://ex/a b`, which no reader of the answer takes.
- owlmake: Makes none, so the variable stays unbound, as SPARQL has it.

### `STRLANG()` with a text that is no language tag, in a query

*fault: writes an invalid file; ODK 1.6, 1.6.1, 1.7*

- The tool: Writes the text as the tag, `"a"@x y`, which no reader of the answer takes.
- owlmake: Gives nothing.

### Values a query of ROBOT gets wrong

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: `ROUND()` gives 9.2E18 for infinity and for any greater number, and 0 for `NaN`; `YEAR()` gives 44 for the year -44; `xsd:long(true)` is an `xsd:integer`; `SUBSTR("abc", 0)` leaves the last character out.
- owlmake: Gives the number rounded, the year with its sign, a value of the datatype that is asked for, and the text to its end.

### The flag `x` of `REGEX()` and `REPLACE()` in a query

*fault: refuses a valid input; ODK 1.6, 1.6.1, 1.7*

- The tool: Refuses the query.
- owlmake: Leaves the blanks of the pattern out.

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

### How the classes of a subset are related, in `ontology-release-runner`

*fault: changes what is said; ODK 1.6, 1.6.1, 1.7*

- The tool: Leaves a class below nothing where the classes it is below are below each other, and writes `R some X` for `R only X` and for `R max 1 X`.
- owlmake: Writes the class below each of them, `R only X` as it is, and nothing for `R max 1 X`, as `--extract-ontology-subset` does.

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

### A mapping with no confidence, in Turtle

*fault: changes what is said; ODK 1.6.1*

- The tool: Says that its confidence is `NaN` where another mapping of the set has one.
- owlmake: Says nothing of it.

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

### Rows that stand twice in `babelon merge`

*convention; ODK 1.6*

- The tool: Writes a row as often as its tables have it.
- owlmake: Writes it once.

## Semantic SQL

### Relations in an ontology database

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
