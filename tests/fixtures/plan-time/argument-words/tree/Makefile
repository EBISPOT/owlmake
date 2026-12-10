FOUND = $(foreach V,$(notdir $(wildcard pieces/*.txt)),pieces/$V)

out.txt:
	printf "%s\n" $(addprefix -d , $(FOUND)) > $@
