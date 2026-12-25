# A switch decides what a variable is that nothing names whole: a run that turns it on has
# what the other half gives, wherever the name is put together.
X = false
KIND = a
OF_KIND = $(ID_$(KIND))
of = $(ID_$(1))

all: direct.txt through.txt called.txt each.txt a.stem needs.txt

ifeq ($(X),true)
ID_a = one
ID_b = uno
FROM_a = src/one.txt
extra.txt:
	echo extra > $@
else
ID_a = two
ID_b = dos
FROM_a = src/two.txt
endif

direct.txt:
	echo "$(ID_$(KIND))" > $@

through.txt:
	echo "$(OF_KIND)" > $@

called.txt:
	echo "$(call of,b)" > $@

each.txt:
	echo "$(foreach kind,a b,$(ID_$(kind)))" > $@

%.stem:
	echo "$(ID_$*)" > $@

needs.txt: $(FROM_$(KIND))
	cat $< > $@
