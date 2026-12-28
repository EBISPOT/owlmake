# A `#` inside `$(…)` or `${…}` opens no comment, and the backslash before one stays: a
# command reads `\#` where it stands, and so does a function.

BY_COMMAND := $(shell echo a \#b c)
BY_NAME = $(shell echo a \#b c)
IN_BRACES := ${shell echo a \#b c}
IN_QUOTES := $(shell printf '%s' 'x\#y')
ADDED += $(shell echo \#b c)
DEFAULT ?= $(shell echo \#b c)
SPLIT := $(shell echo a \
  \#b c)
SUBSTITUTED := $(subst \#,X,a\#b) $(subst #,Y,a#b)
STRIPPED := $(strip  \#b )
NESTED := $(subst $(firstword \# b),X,$(strip a\#b))
export EXPORTED := $(shell echo \#b c)

# Outside of one a `#` opens a comment. A backslash before it makes it text, and of
# several backslashes before it half are left.
EMPTY :=
TEXT := a\#b$(EMPTY)# note
HALVED := a\\\#b$(EMPTY)# note
COMMENT := a\\# note
AFTER := $(shell echo a \#b)\#c$(EMPTY)# note $(
NO_REFERENCE := $$(a# note )

ifeq ($(subst \#,1,a\#),a1) # note
FUNCTION := one
else
FUNCTION := other
endif
ifeq (a\#b,a\#b)
WORDS := one
else
WORDS := other
endif

define LINES
$(strip a \#b)
a \# b # c
endef

goals: commands.txt functions.txt text.txt conditionals.txt defined.txt recipe.txt $(subst \#,1,one\#).txt # note

commands.txt:
	printf '[%s]\n' '$(BY_COMMAND)' '$(BY_NAME)' '$(IN_BRACES)' '$(IN_QUOTES)' > $@
	printf '[%s]\n' '$(ADDED)' '$(DEFAULT)' '$(SPLIT)' "$$EXPORTED" >> $@

functions.txt:
	printf '[%s]\n' '$(SUBSTITUTED)' '$(STRIPPED)' '$(NESTED)' > $@

text.txt:
	printf '[%s]\n' '$(TEXT)' '$(HALVED)' '$(COMMENT)' '$(AFTER)' '$(NO_REFERENCE)' > $@

conditionals.txt:
	echo $(FUNCTION) $(WORDS) > $@

defined.txt:
	printf '[%s]\n' $(foreach word,$(LINES),'$(word)') > $@

# A recipe line is the shell's: a `#` in it is text wherever it stands in quotes.
recipe.txt:
	echo '$(shell echo a \#b) $(subst \#,1,a\#)' \# "#" > $@ # note
	$(eval GIVEN := $(subst \#,1,x\#)y)
	echo '[$(GIVEN)]' >> $@

one1.txt:
	echo one > $@
