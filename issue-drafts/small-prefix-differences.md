# Four small differences from ROBOT where a line gives prefixes or goes on after `verify`

Suggested priority: low. They may fit best as lines in the catch-all, #66.

## What happens

All four are the same by hand and in a recipe, compared with ROBOT 1.9.11:

1. `robot --prefix "ex: http://example.org/" explain … remove … -o out.ofn`: run by hand, owlmake declares `ex` in `out.ofn`. ROBOT does not, as `--prefix` is only for reading. ROBOT also gives the ontology a made-up name (`urn:unnamed:ontology#ont9`), and owlmake gives it none, in a recipe too.
2. `robot --prefix "ex: http://example.org/" measure --prefixes q.json …`, where `q.json` calls the same address `ey`: ROBOT's table has `ey`, owlmake's has `ex`. The same with `--add-prefixes q.json`.
3. `robot --prefix … --prefix … export-prefixes`: ROBOT lists the prefixes the line adds at the end, in the order given. owlmake puts one the built-in list also has (`GO`) at its place in the alphabet.
4. `robot verify -i edit.ofn --queries none.rq export --header ID --export out.csv`: ROBOT stops after the `verify` passed, with an error and no `out.csv`. owlmake goes on and writes the table.

## What should happen

The first three should be as ROBOT has them. The fourth is ROBOT failing where owlmake does what the line asks, and may be left as it is.

## Who is affected

Few: a line needs two names for one address, or a command after `explain` or `verify`. Nothing in the files the ODK generates does this.

## How to reproduce

Run the lines above over an ontology with a class `<http://example.org/A>`, with `q.json` holding `{"@context": {"ey": "http://example.org/"}}`.

Found while fixing #795.
