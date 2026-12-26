# A comma between braces inside a make function is read as part of the text

Suggested priority: low

## What happens

In `$(subst a,{b,c},xax)`, GNU Make sees three commas that separate arguments, because only round brackets count inside a call written with round brackets. owlmake treats `{b,c}` as one piece. The function gets other arguments than in `make`, and the text it gives is wrong or empty, with no message. The same happens the other way round, with round brackets inside `${…}`.

## What should happen

Inside `$(…)` only `(` and `)` are paired, and inside `${…}` only `{` and `}`, as in GNU Make.

## Who is affected

Makefiles that pass text with braces and commas to a make function, such as a shell pattern `{a,b}` or a piece of JSON. I know of no OBO repository that does.

## How to reproduce

| Recipe line | GNU Make 4.3 | owlmake |
| --- | --- | --- |
| `echo "[$(subst a,{b,c},xax)]"` | `[c},x{bx]` | `[x{b,c}x]` |
| `echo $(addprefix {a,b c)` | `{ab {ac` | an empty line |
| `echo "[${subst a,(b,c),xax}]"` | `[c),x(bx]` | `[x(b,c)x]` |
