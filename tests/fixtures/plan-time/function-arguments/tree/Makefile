# What a function is given is what is written between its commas: a blank after a
# comma is part of an argument, and a comma or a blank a variable holds parts none.
empty :=
space := $(empty) $(empty)
comma := ,
LIST = one two three
HELD = one, two
JOINED := $(subst $(space),|,$(LIST))
halves = $(subst $(1), ,$(2))
NEEDS = $(patsubst %, src/%.txt, one two)

all: blanks.txt commas.txt order-only.txt note-x.y.txt

blanks.txt: $(NEEDS)
	echo "[$(subst +, ,a+b)] [$(subst +,  - ,a+b)] [$(subst  +,-,a+b)] [$(subst ,!,a b)]" > $@
	echo "[$(patsubst %.c, %.o ,a.c b.c)] [$(patsubst %.c ,%.o,a.c)]" >> $@
	echo "[$(words $(subst -, ,a-b-c))] [$(word 2,$(call halves,+,a+b))]" >> $@
	echo "[$(addprefix -i $(space),$^)] [$(JOINED)]" >> $@

commas.txt: $(NEEDS)
	echo "[$(subst $(space),$(comma),$(LIST))] [$(subst $(comma),;,$(HELD))]" > $@
	echo "[$(subst b,x,a,b,c)] [$(patsubst %,x-%,a b,c)] [$(filter-out $(comma),a , b)]" >> $@
	echo "[$(foreach n,$(LIST),$(n),)] [$(addsuffix .x,$(HELD))] [$(wordlist 1,2,$(HELD) c)]" >> $@

# The order-only prerequisites, each once, and none that is a normal one as well.
order-only.txt: src/one.txt | made src/one.txt made/list.txt made
	echo "[$^] [$|] [$(notdir $|)] [$(words ${|})]" > $@

note-%.txt: src/one.txt | made/%.txt
	echo "[$*] [$|] [$(subst ., ,a.b)]" > $@

made:
	mkdir -p $@

made/%.txt: | made
	echo "$@ after $|" > $@
