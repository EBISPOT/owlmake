# make starts a command itself where nothing in it needs a shell. The programs `echo` and
# `printf` are then run, which leave a backslash that the shell's own read.
C1 := $(shell echo 'a\tb')
C2 := $(shell echo "a\tb")
C3 := $(shell echo -e 'a\tb')
C4 := $(shell echo a\\tb)
C5 := $(shell echo 'a\tb';)
C6 := $(shell printf '%s|%q' 'x\ty' ab)
C7 := $(shell X=1 echo 'a\tb')
C8 := $(shell   echo   'a\tb'  )
C9 := $(shell echo 'a\tb' | cat)
C10 := $(shell echo a=b 'c\td')
C11 := $(shell echo '~;' '\t')
C12 := $(shell cd . && echo 'a\tb')
C13 := $(shell echo '\t' `cat in.txt`)
C14 := $(shell env echo 'a\tb')
C15 := $(shell echo a,b:c%d+e/f@g-h_i.j '\t')

goal: at-once.txt when-read.txt in-a-recipe.txt

at-once.txt:
	printf '%s\n' '1 [$(C1)]' >> $@
	printf '%s\n' '2 [$(C2)]' >> $@
	printf '%s\n' '3 [$(C3)]' >> $@
	printf '%s\n' '4 [$(C4)]' >> $@
	printf '%s\n' '5 [$(C5)]' >> $@
	printf '%s\n' '6 [$(C6)]' >> $@
	printf '%s\n' '7 [$(C7)]' >> $@
	printf '%s\n' '8 [$(C8)]' >> $@
	printf '%s\n' '9 [$(C9)]' >> $@
	printf '%s\n' '10 [$(C10)]' >> $@
	printf '%s\n' '11 [$(C11)]' >> $@
	printf '%s\n' '12 [$(C12)]' >> $@
	printf '%s\n' '13 [$(C13)]' >> $@
	printf '%s\n' '14 [$(C14)]' >> $@
	printf '%s\n' '15 [$(C15)]' >> $@

LATER = $(shell echo 'c\td')
when-read.txt:
	printf '%s\n' '$(LATER)' > $@

in-a-recipe.txt: in.txt
	printf '%s\n' '$(shell echo '$<\t')' '$(shell echo '$<\t'; echo done)' > $@
