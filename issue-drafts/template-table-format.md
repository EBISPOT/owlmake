# `om template` picks the format of a table by its file name differently from ROBOT

Suggested priority: low

Found while fixing #252.

## What happens

- `u.CSV`, with the ending in capitals, is read as if tabs separated its columns, so the
  whole line is one cell and the command fails: `could not interpret template string
  "ID,LABEL"`.
- `u.txt`, and a file with no ending, is read as tab-separated and built.

## What should happen

ROBOT 1.9.11 reads `u.CSV` as a CSV file. It refuses `u.txt` and a file with no ending:
`FILE TYPE ERROR unrecognized file type for: u.txt`.

## Who is affected

A repository whose template file has its ending in capitals can't build with owlmake. The
second difference only matters to someone who relies on the refusal.

## How to reproduce

```
printf 'ID,Label\nID,LABEL\nhttp://example.org/a,A\n' > u.CSV
om template -t u.CSV -o t.ofn
```
