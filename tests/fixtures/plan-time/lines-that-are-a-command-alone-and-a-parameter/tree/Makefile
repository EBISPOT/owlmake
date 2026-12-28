# Each line that is a command alone runs once, where the file is read, and what stands
# below it finds what it did.
DIR ?= tmp
A := $(shell cat n.txt)
$(shell mkdir -p $(DIR)) # the folder the recipes write in
$(shell echo $(A)-again > n.txt)
B := $(shell cat n.txt)
$(shell echo line >> $(DIR)/log.txt)
$(shell echo line >> $(DIR)/log.txt)
write = $(shell echo $(1) >> $(DIR)/log.txt)
$(call write,called) $(strip $(shell echo beside >> $(DIR)/log.txt))
$(foreach word,one two,$(call write,$(word)))
$(shell echo $(shell cat n.txt; echo inner >> $(DIR)/log.txt) >> $(DIR)/log.txt)
C := $(shell echo assigned >> $(DIR)/log.txt)
$(C)

out.txt:
	echo '$(A) $(B)' | cat - $(DIR)/log.txt > $@

other.txt:
	echo other > $@
