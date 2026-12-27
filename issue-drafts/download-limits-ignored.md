# owlmake ignores the time limits and the number of tries a recipe gives `curl` and `wget`

Suggested priority: low

## What happens

owlmake reads `wget -t`/`--tries`, `-T`/`--timeout` and `--waitretry`, and curl's `--max-time`, `--connect-timeout`, `--retry` and their relatives, and does nothing with them. It always waits up to five minutes for a server that has gone silent, and always tries five times.

So a download can succeed in owlmake where the recipe's own limits would have ended it, and a build can wait much longer on a dead server than the recipe allows. Nothing is said about it.

## What should happen

A limit in the recipe is kept: `wget -T 20` and `curl --max-time 200` stop waiting after that long, and `wget -t 1` tries once.

`wget --read-timeout` is kept already (#819). It can show the way.

## Who is affected

Recipes with a server that is slow or down. ODK's own mirror rules use `curl --retry 4 --max-time 200`, so most ODK repositories have such a line. The file a successful download writes is the same.

## How to reproduce

Serve a file at `/slow` that waits 1.5 seconds before it answers, and one at `/busy` that answers the first request with a 503.

```make
a:
	wget -q -t1 -T1 http://127.0.0.1:8310/slow -O $@
b:
	wget -q -t1 http://127.0.0.1:8310/busy -O $@
c:
	curl -sf --max-time 1 http://127.0.0.1:8310/slow -o $@
```

`make a`, `make b` and `make c` each fail (GNU Make 4.4.1, wget 1.25.0, in the current ODK image). `om make` builds all three.
