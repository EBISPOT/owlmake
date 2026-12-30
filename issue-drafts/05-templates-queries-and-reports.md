Templates, queries, reports and exports drop text or write files that are not valid, as ROBOT does

## What happens

This lists 11 faults. ROBOT has every one, and owlmake copies them in every run.

Templates:

1. **Backslashes disappear.** A cell `path C:\temp\new` gives the comment `path C:tempnew`.
2. **An opening quote disappears after a blank.** A cell ` "quoted" text` gives `quoted" text`.
3. **A number range is refused for want of a blank.** `'dat' some xsd:integer[<5]` is refused in a cell and `[< 5]` is read. In a Manchester file both are read.
4. **An empty annotation is added.** The cell `a||b` under `A rdfs:comment SPLIT=|` gives three comments, one of them empty.

Queries:

5. **An answer with nothing in it is an empty file.** `om query --format json` over an ontology without a match writes 0 bytes, which no JSON reader accepts. The same goes for SPARQL's XML, RDF/XML and JSON-LD. A CSV has no header line.
6. **An `.obo` or `.ofn` file with Turtle in it.** A CONSTRUCT query whose output is called `x.obo` or `x.ofn` writes Turtle under that name, and ends well.

Reports:

7. **JSON and YAML reports leave out what is wrong.** Where the value is a text, such as a label, only the subject is given: no property and no value. The TSV has all three.
8. **A violation is counted and not shown.** If the query of a rule has no `?property` column, the run says "Violations: 2" and the TSV, CSV and HTML files have no row for them.
9. **Terms of other people are skipped.** Any subject whose address contains `/owl#` or `/rdf-schema#` is passed over, such as `http://q.org/owl#Foo`.

Export:

10. **Names in expressions are changed.** Two blanks in a name become one, and a quote in a name is not escaped, so the expression cannot be read again.
11. **One of two labels is left out.** The LABEL column holds one, and nothing says that there is another.

## What should happen

1. to 4. A cell is taken as it is written, a range is read with and without the blank, and nothing empty is added.
5. An empty answer is a valid file of its format: an empty JSON result, a CSV with its header.
6. The output is written in the format its name asks for, or the name is refused.
7. to 9. Every violation that is counted is shown, with its property and value, and only the real OWL and RDFS vocabularies are skipped.
10. and 11. Names are written as they are, with quotes escaped, and every label is given.

The rule is that of #1220: by default owlmake gives the correct result, and it writes what the tool writes only for a file that emulates a release whose tool has the fault. Each of these then goes into the one list of #1220.

## Who is affected

People who keep terms in templates (1 to 4), and anyone whose script reads the answer of a query or a report (5 to 9). Point 5 breaks a pipeline just when a check has found nothing. A build that goes by the empty file itself, as `test ! -s report.csv` does, would notice the change of point 5.

Suggested priority: low

## Compared with

ROBOT 1.9.11 of `obolibrary/odkfull:v1.7`. All 11 were run in owlmake and in ROBOT, and gave the same. (In point 6 the statements stand in another order.)
