# Of the brackets in a call only the kind that opens it is paired: a comma between two of the
# other kind parts two arguments, and one of the other kind may stand alone.
JOINED := $(subst a,{b,c},xax)
OPENED = ${subst x,(,xa} $(subst x,},xa)
told = <$(1)|$(2)|$(3)>

ifeq ($(addprefix {a,b c),{ab {ac)
SAID = as one
else
SAID = as two
endif

out.txt: ${subst q,(,in.txt}
	echo '$(JOINED) $(OPENED) $(SAID)' > $@
	echo '$(addprefix {a,b c) ${subst a,(b,c),xax}' >> $@
	echo '$(subst a,(b,c),xax) ${subst a,{b,c},xax}' >> $@
	echo '$(if a,{b,c}) ${if a,(b,c)} $(or ,{,b})' >> $@
	echo '$(foreach x,{a,b},$(x)-)' >> $@
	echo '$(call told,{a,b},c) ${call told,(a,b),c} $(call told,(a,b),c)' >> $@
	echo '$(call subst,a,b,xa,ya)' >> $@
	echo '$(subst x,1,{"a": x, "b": x})' >> $@

${subst q,(,in.txt}:
	echo $@ > $@
