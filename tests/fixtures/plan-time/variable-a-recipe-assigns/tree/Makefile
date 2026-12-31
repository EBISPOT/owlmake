# A recipe line may assign variables (`$(eval NAME := VALUE)`): what stands after it, in its own line and
# the lines below, reads them.
LIST = a b
KEPT = as written
define assign
$(eval $(1) := $(2))
endef
SIX = $(eval W := 6)

marked.txt:
	@$(eval X1 := 1)
	-$(eval X2 := 2)
	@-$(eval X3 := 3)
	@ $(eval X4 := 4)
	echo $(X1) $(X2) $(X3) $(X4) > $@

beside.txt:
	echo before $(Y1)$(eval Y1 := 1)after $(Y1) > $@
	echo two$(eval Y2 := 2) \
	  lines $(Y2) >> $@
	true $(eval Y3 := 3)
	echo $(Y3) >> $@

several.txt:
	$(eval Z1 := 1)$(eval Z2 := 2)
	@$(eval Z3 := 3) ${eval Z4 := 4}
	echo $(Z1)$(Z2)$(Z3)$(Z4) > $@

added.txt:
	$(eval LIST += c)
	$(eval NEW += d)
	$(eval NEW += e)
	$(eval KEPT ?= never)
	$(eval ONCE := f)
	$(eval ONCE += $$(LATE)g)
	$(eval LATE := h)
	echo $(LIST) / $(NEW) / $(KEPT) / $(ONCE) > $@

when-read.txt:
	$(eval V := 1)
	$(eval LAZY = v$$(V))
	$(eval NOW := v$$(V))
	$(eval V := 2)
	echo $(LAZY) $(NOW) > $@

by-function.txt:
	$(foreach n,a b c,$(eval IS_$(n) := <$(n)>)$(eval ALL := $(ALL)$(n)))
	$(call assign,CALLED,7)
	@$(SIX)
	$(eval NAMED_$@ := 8)
	echo '$(IS_a)$(IS_b)$(IS_c)' $(ALL) $(CALLED) $(W) $(NAMED_by-function.txt) > $@

text.txt:
	$(eval HASH := a \# b)
	$(eval PAREN := (a) b)
	$(eval EQUALS = a:=b)
	$(eval NOTHING :=)
	$(eval )
	echo '$(HASH) $(PAREN) $(EQUALS) <$(NOTHING)>' > $@

# Every line is read before the first of them runs, so `$(READ)` is the file as the recipe finds it.
command.txt:
	cp in.txt was.txt
	echo rewritten > in.txt
	@$(eval READ := $(shell cat in.txt))
	$(eval AGAIN = $$(shell cat in.txt))
	$(eval TICKS := `cat in.txt`)
	echo $(READ) $(AGAIN) $(TICKS) > $@
	mv was.txt in.txt

branch.txt:
	@$(eval ON := yes)
	if [ "$(ON)" = yes ]; then echo on > $@; else echo off > $@; fi

# A target's own variable goes before one the recipe assigns.
own.txt: OWN = its own
own.txt:
	$(eval OWN := of the recipe)
	echo $(OWN) > $@

ontology.ofn: a.ofn
	@$(eval IRI := http://example.org/$@)
	robot annotate -i $< --ontology-iri $(IRI) -o $@

names.txt:
	$(eval FILES := x.c y.c)
	@$(eval OUT := $@)
	echo $(FILES:.c=.o) $(words $(FILES)) > $(OUT)
