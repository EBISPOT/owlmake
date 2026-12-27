# A value given to a run with a blank after it is taken without the blank where a file name is made of it

Suggested priority: low

## What happens

With `out.txt: $(X).txt` and `X = a`, `om make out.txt 'X=a '` builds as if the run had said `X=a`. The blank
is dropped without a word, and the build succeeds. It is so with the Makefile in the tree and from the plan
alone.

## What should happen

GNU Make keeps the blank. The line then names two files, `a` and `.txt`, and make stops because it has no
rule for `a`. owlmake should do the same, or refuse the value by name.

## Who is affected

Somebody who types a blank inside the quotes by mistake, or a workflow that puts the value together from
parts. The build does what they probably meant, so the harm is small.

## How to reproduce

    X = a
    out.txt: $(X).txt
    	echo "[$^]" > $@
    %.txt:
    	echo $@ > $@

`make out.txt 'X=a '` (GNU Make 4.3) fails and writes nothing. `om make out.txt 'X=a '` writes `[a.txt]`.

Found while fixing #723.
