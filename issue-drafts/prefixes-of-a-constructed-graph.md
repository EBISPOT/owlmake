# A constructed graph loses the query's prefixes when one of them holds the word "ask" or "select", and gains those that are commented out

Suggested priority: low

Found while fixing #560.

## What happens

`om query` writes a CONSTRUCT's graph with the prefixes the query declares. It finds them by searching the query's text, not by reading the query, and two things go wrong:

- The search stops at the first `CONSTRUCT`, `SELECT`, `ASK`, `DESCRIBE`, `INSERT` or `DELETE` it meets, in any case and inside any word. With `PREFIX t: <http://x.org/tasks#>` it stops inside `tasks`, so `t:` and every prefix after it are missing from the file, and the names that use them are written as whole IRIs.
- A declaration in a comment counts: `# PREFIX old: <http://old.org/>` puts `old:` in the file.

The graph itself is right. This is so for `--format ttl`, `xml` and `jsonld`.

## What should happen

The file has the prefixes the query declares, no more and no fewer.

## Who is affected

Anyone who builds a file with a CONSTRUCT and reads or compares its text. An RDF tool reads the same graph from it.

## How to reproduce

Write `q.rq`:

    # PREFIX old: <http://old.org/>
    PREFIX t: <http://x.org/tasks#>
    PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
    CONSTRUCT { t:a rdfs:label "x" } WHERE { }

and run `om query -i any.owl --format ttl --query q.rq out.ttl`. The file declares `old:` alone. ROBOT's declares `t:` and `rdfs:`. The search is `query_prefixes` in `src/sparql.rs`.
