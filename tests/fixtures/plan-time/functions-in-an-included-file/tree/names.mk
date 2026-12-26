NAMES := $(sort $(WORDS))
PAIRS = $(join $(NAMES),$(addprefix .,$(NAMES)))
tag = <$(1)-$(or $(2),none)>
