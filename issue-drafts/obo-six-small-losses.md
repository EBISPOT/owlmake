Six small things that an OBO file still loses or changes, as ROBOT does

Found while working on #1240, and not in its list. ROBOT has every one, and owlmake copies them in every run. In the examples `X_1`, `X_2` … are classes and `R_1` is a relation under `http://purl.obolibrary.org/obo/`.

## What happens

1. **A synonym with two types keeps one.** With both `hasSynonymType x_ab` and `hasSynonymType x_cd` on the synonym `"s"`, the file has `synonym: "s" EXACT x:cd []`. The first type is gone.
2. **Blanks at the ends of a text are lost.** `rdfs:comment " a comment "` and the reference `" Y:1"` come back as `"a comment"` and `"Y:1"`. EFO has a few such references, all of them typing errors.
3. **The address in a macro is cut short.** The text of an `expand_expression_to:` that says `<http://purl.obolibrary.org/obo/BFO_0000051> some ?Y` is written `BFO_0000051 some ?Y`, and reads back so. That is another text, in which a tool that expands the macro may not find the relation. CL's `eye_upper_slim.owl` has such macros, from RO.
4. **A relation marked as a metadata tag stops being a relation.** With `oboInOwl:is_metadata_tag true` stated of the object property `R_1`, the file reads back with `R_1` as an annotation property, and `X_1 below R_1 some X_2` as a note on `X_1`.
5. **An alternative id of a relation makes a relation.** `oboInOwl:hasAlternativeId "R:7"` stated of `R_1` is written `alt_id: R:7`. Read back, there is an obsolete relation `R:7` that the ontology did not have. An alternative id of a class makes an obsolete class in the same way: UBERON's `musculoskeletal.owl` comes back with 835 of them.
6. **A subset or a synonym type with a brace in its address makes a file nobody can read.** For the subset `http://e.org/sub{8}` the header has `subsetdef: http://e.org/sub{8} ""`, and both owlmake and ROBOT stop at the brace. In the other lines the brace is written `\{`, which both read. The `id:` line of a term has the same gap.

## What should happen

Reading the file gives back what the ontology said:

- 1, 4: the statement goes into the `owl-axioms:` line. For 4 the `[Typedef]` must not say `is_metadata_tag: true`.
- 2: a blank at the start or the end of a text is written `\W`, the sign the OBO format has for it.
- 3: the address is written in full.
- 5: the header says which alternative ids are not merged terms, or the line is left out and the statement goes into `owl-axioms:`.
- 6: a brace is written `\{` and `\}` in these lines too.

By the rule of #1220 a build that emulates an ODK release keeps the bytes it has now, by entries in the list.

## Who is affected

Nobody is known to be hurt. Point 3 is the one to look at first, because it is met in a real file and changes a text that another program acts on.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. Each of the six was run in owlmake and in ROBOT. The files are the same but for the `owl-axioms:` line owlmake has since #1240.
