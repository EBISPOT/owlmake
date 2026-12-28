# A variable may have any name but one with a blank or a `:`, `#` or `=` in it, one made
# of other variables among them.
N = NAME
$(N) = one
$(N)_A := two
A_$(N)_B = three
$(N)_A += and more
${N}_C ?= four
$(N) ?= not this one
export $(N)_D = five
define $(N)_E
six $(LATER)
endef
LATER = later
N = OTHER
$(N)_A = seven

a/b = eight
a+b,c = nine
a%b := ten
a/b += and more

# A word that opens a line of another kind is a name where an operator follows it.
override = eleven
export = twelve
define = thirteen
undefine := fourteen
include = fifteen
-include = sixteen
ifeq = seventeen
else = eighteen
endif = nineteen
override override = twenty

$(N)_NEEDS = part.txt
with/slash = other.txt

all: out.txt
out.txt: $(OTHER_NEEDS) $(with/slash)
	cat $^ > $@
	echo "$(NAME), $(NAME_A), $(A_NAME_B), $(NAME_C), $$NAME_D, $(NAME_E), $(OTHER_A)" >> $@
	echo "$(a/b), $(a+b,c), $(a%b)" >> $@
	echo "$(override), $(export), $(define), $(undefine), $(include), $(-include)" >> $@
	echo "$(ifeq), $(else), $(endif)" >> $@
%.txt:
	echo "$@" > $@
