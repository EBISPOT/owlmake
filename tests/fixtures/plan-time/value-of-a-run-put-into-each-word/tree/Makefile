# A function puts what a run gives a variable into each word of its answer, as it is.
# `patsubst` reads a `%` of what it puts ahead of its own, so a value may have none there.
ab ?= one
cd = two
FILES = $(addprefix $(ab)-,x y)

out.txt: z.p
	echo "$(FILES)" "$(addsuffix .$(cd),x y)" "$(subst x,$(cd),xyx)" > $@
	echo "$(patsubst %.a,%-$(ab),p.a q.a r)" "$(foreach n,p q,$(addsuffix $(ab),$(n)))" >> $@
	cat $< >> $@

%.p:
	echo $(patsubst %,$(ab)-%,$*) > $@
