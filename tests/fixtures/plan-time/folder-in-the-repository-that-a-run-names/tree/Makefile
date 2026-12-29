# The folder rules read from is a run's to name, and stands in the repository: a rule of the
# build may make the file that is needed there.
DIR ?= data

all: out.txt parts.txt a.cp b.stat ordered.txt

out.txt: $(DIR)/a.txt k.txt
	cat $^ > $@

# What is made of the name is made of the one the run gives.
parts.txt: $(DIR)/a.txt $(DIR)/b.txt
	echo "$(notdir $^) $(dir $<) $(<D) $(<F) $(suffix $<) $(basename $<) $(<:.txt=.owl) $(patsubst $(DIR)/%,%,$^)" > $@

%.cp: $(DIR)/%.txt
	cat $< > $@

b.stat: %.stat: $(DIR)/%.txt
	echo "$* $$(cat $<)" > $@

ordered.txt: k.txt | $(DIR)/a.txt
	cat $< $| > $@

other/a.txt: src.txt
	mkdir -p $(@D)
	echo "a made of $$(cat $<)" > $@

other/%.txt: src.txt
	mkdir -p $(@D)
	echo "$* made by a pattern of $$(cat $<)" > $@
