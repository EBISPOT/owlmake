Two comments in the source point to settings that are no longer there

## What happens

Two comments tell the reader to look something up that does not exist any more:

- `src/io/obo.rs`, at the arms that record individuals: "see `INSTANCE_FRAMES`".
- `src/io/obograph.rs`, at the edge from an individual to a class: "See `INDIVIDUAL_RESTRICTIONS`".

Both were switches of their own. What they decided is now decided by two entries of the list in `src/emulation/list.rs`: `OboLosesIndividuals` and `GraphLosesIndividualsRelations`.

## What should happen

Each comment names the entry of the list, as the one beside `value_meta` in `src/io/obograph.rs` does.

## Who is affected

Only people who read the source. What owlmake writes is right.

Suggested priority: low

## Compared with

Nothing outside the repository. A search of `src` on dev 6d541234 finds each name in its comment and nowhere else.
