# A plain assignment below an `override` line replaces the variable, where make ignores it

Suggested priority: low

## What happens

A Makefile can mark an assignment `override`, so that nothing else changes the
variable. When a later line assigns the same variable without `override`,
owlmake takes the later value. It says nothing about it, and the build is made
with the wrong value.

## What should happen

The later line should be ignored, as GNU Make ignores it. That goes for `=`,
`:=` and `+=`: once a variable is marked `override`, only a line that is also
marked `override` changes it.

## Who is affected

A repository whose Makefile marks a variable `override` and assigns it again
further down, or in a file it includes. An ODK repository could do this by
marking a variable in one file that another one also sets. No real repository
is known to do it.

## How to reproduce

```make
override MODE = plain
MODE = fast

out.txt:
	echo "$(MODE)" > $@
```

`make out.txt` (GNU Make 4.3) writes `plain`. `om make out.txt` writes `fast`.

With `MODE += fast` as the second line, make still writes `plain`, and owlmake
writes `plain fast`.
