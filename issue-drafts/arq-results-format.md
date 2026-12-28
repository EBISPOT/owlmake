# `om arq --results` writes tab-separated values whatever format it is asked for

Suggested priority: low

Found while fixing #123.

## What happens

`om arq --results csv`, `json`, `xml` and `text` all write the table that `--results tsv` writes, and end with success. So does a format that does not exist.

## What should happen

The format the command line names, as Jena's `arq` writes it, or an error that says owlmake does not write it. With `--results csv`, `SELECT ?c ?l` over data without a match writes `c,l` in Jena 6.2.0.

## Who is affected

A recipe that pipes `arq --results csv` or `--results json` into another tool. The recipe goes on with a file in the wrong format.

## How to reproduce

    om arq --data in.ttl --query q.rq --results csv

for any data file and any SELECT query.
