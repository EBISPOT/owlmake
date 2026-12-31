X := $(X) inside
Y ?= from the file
define SAY
echo one >> $@
echo two >> $@
endef
