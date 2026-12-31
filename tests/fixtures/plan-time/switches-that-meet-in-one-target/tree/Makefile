X = true
Y = true
Z = false

# Each switch gives one of a target's two prerequisites.
ifeq ($(X),true)
A = xa.txt
all: x.txt
x.txt: xa.txt
	cp $< $@
else
A = xb.txt
endif
ifeq ($(Y),true)
B = ya.txt
all: y.txt
y.txt: xa.txt
	cp $< $@
else
B = yb.txt
endif

all: both.txt inner.txt deep.txt said.txt word.txt one.sum
	touch $@

both.txt: $(A) $(B)
	cat $^ > $@

# One stands inside the other.
ifeq ($(X),true)
inner.txt: xa.txt
	cat $^ > $@
else
ifeq ($(Y),true)
inner.txt: xb.txt ya.txt
	cat $^ > $@
else
inner.txt: xb.txt yb.txt
	cat $^ > $@
endif
endif

# And the other has a say in one half alone.
ifeq ($(X),true)
ifeq ($(Y),true)
deep.txt: xa.txt ya.txt
	cat $^ > $@
else
deep.txt: xa.txt yb.txt
	cat $^ > $@
endif
else
deep.txt: xb.txt
	cat $^ > $@
endif

# Three of them have a part in one recipe.
ifeq ($(Z),true)
LAST = $(A) and $(B)
all: z.txt
z.txt: xa.txt
	cp $< $@
else
LAST = nothing
endif
said.txt:
	echo "$(A) $(B) $(LAST)" > $@

# One says whether a variable is exported, and another what it is.
ifneq ($(X),true)
export WORD
endif
ifeq ($(Z),true)
WORD = last
else
WORD = first
endif
word.txt:
	echo "[$$WORD]" > $@

# And two in a pattern rule.
%.sum: %.txt $(A)
	cat $^ $(B) > $@
