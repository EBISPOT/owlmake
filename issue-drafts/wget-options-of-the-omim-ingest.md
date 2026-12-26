# owlmake's `wget` lacks four options that the OMIM ingest uses

Suggested priority: medium

## What happens

owlmake refuses a target whose recipe calls `wget` with `--retry-connrefused`, `--read-timeout=…`, `--continue` or `--progress=…`. It names the options and builds nothing for that target.

## What should happen

owlmake takes the four options. `--continue` goes on with a partly downloaded file, `--read-timeout` limits how long it waits for data, `--retry-connrefused` also tries again when the server refuses the connection, and `--progress` only changes what is printed.

## Who is affected

The OMIM ingest: its target `fetch-hgnc` downloads the HGNC gene table with all four.

## How to reproduce

```make
fetch:
	wget --retry-connrefused --read-timeout=20 --continue --progress=bar:force "https://example.org/a.txt" -O a.txt
```

`om make fetch` stops with "cannot run target `fetch`: unsupported option `wget --retry-connrefused`; …".
