A template row without a label gives its class to rows without a type under ROBOT, and stops the build of RBO under owlmake

## What happens

RBO's `src/templates/RBO_classes.tsv` has 412 rows, and the column for a row's type is empty in all of them. Two rows, `obo:RBO_00010021` "radon dosimeter" and `obo:RBO_00010066` "mass number", have the label of an individual that is in the ontology already, so both tools take them for individuals. An individual needs a type, and there is none in the row.

- **ROBOT** builds the file. It writes that both are of the class `obo:OBI_0302889`, "planned irradiation". The reason is row 283: it is the row of that class, and its label is empty. ROBOT takes the empty text for the name of the class, and then looks up the empty type of the two rows.
- **owlmake** refuses the file: `TYPE: MANCHESTER PARSE ERROR the expression () cannot be parsed: empty class expression`, for lines 364 and 409.

The same in small: an individual `obo:X_9` with the label "nine" in the input, and this template:

```
ID	Label	Type	Parent
ID	LABEL	TYPE	C %
obo:X_2			obo:X_1
obo:X_9	nine		obo:X_1
```

ROBOT writes `ClassAssertion(obo:X_2 obo:X_9)`. Without the row of `obo:X_2` it refuses the file as owlmake does.

owlmake has half of this already. Where a class of the *input* has an empty label (`rdfs:label ""`), it does what ROBOT does and writes the type, in every run.

## What should happen

What ROBOT writes is wrong: nobody said that a radon dosimeter is a planned irradiation. So this belongs in the list of what the tools get wrong (`src/emulation/list.rs`), under "What a tool gets wrong" in `CLAUDE.md`:

- A build that emulates a ROBOT with this fault takes an empty label for a name, of a row and of the input alike. RBO's `owlmake.yaml` says `emulate_odk_version: 1.5.4`, so RBO builds again.
- Any other run takes it for no name, of a row and of the input alike, and refuses the two rows. The message should say what to do: the row has no type, and its label is that of an individual.

In the code it is one line, in `Names::add_row` of `src/cmd/template.rs`, and the same condition in `add_entities`. It was not done here because an entry needs a run of the ROBOT of ODK 1.6, 1.6.1 and 1.7 as well.

RBO should also hear of it: line 283 wants a label, and lines 364 and 409 share their labels with individuals.

## Who is affected

RBO. Its checks and its release pass as long as nobody touches the templates, since the files made from them are committed. The next edit of `RBO_classes.tsv` has the file made again, and then `make test`, the release and `recreate-components` all fail with owlmake. With ROBOT they pass, and the two wrong statements are in the release today.

Nothing else stops RBO. With that one line changed, for a trial, none of its 121 targets fails with owlmake alone. Without it 24 do.

Suggested priority: high

## Compared with

ROBOT 1.9.7 (`obolibrary/odkfull:v1.5.4`), as RBO's own build runs it. ROBOT 1.9.6 gives RBO's file the same two types, with the same bytes in three runs. The small file was built with ROBOT 1.9.5, 1.9.6 and 1.9.7, which all write the wrong type.
