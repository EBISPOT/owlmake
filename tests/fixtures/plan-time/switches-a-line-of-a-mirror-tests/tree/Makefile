# A line that is left to its shell and makes a mirror asks the switches itself.
MIR=true
IMP=true # Global parameter to bypass imports
IMP_LARGE=true # Global parameter to bypass handling of large imports
ROBOT=robot
all: mirror/a.owl
define mirror-ontology
	@if [ "$(strip $(MIR))" = "true" ] && \
			[ "$(strip $(IMP))" = "true" ] && \
			[ "$(strip $(IMP_LARGE))" = "true" ]; then \
		echo "*** mirroring $(strip $(1)) ***"; \
		base=$(if $(strip $(2)),$(strip $(2)),src); \
		cp $$base/$(strip $(1)).ofn tmp/$(strip $(1)).temp.ofn && \
		$(ROBOT) convert \
			--input tmp/$(strip $(1)).temp.ofn \
			--output tmp/mirror-$(strip $(1)).owl || exit 1; \
		rm -f tmp/$(strip $(1)).temp.ofn; \
		if [ "$(strip $(3))" = "force" ] || \
				! (cat mirror/$(strip $(1)).owl 2>/dev/null | cmp -s - tmp/mirror-$(strip $(1)).owl) ; then \
			cat tmp/mirror-$(strip $(1)).owl > mirror/$(strip $(1)).owl; \
		fi; \
	fi
endef
.PHONY: mirror-a mirror-b
mirror-a:
	$(call mirror-ontology,a,,force)
mirror-b:
	$(call mirror-ontology,b)
mirror/%.owl:
	$(call mirror-ontology,$*)
listed.txt:
	ls mirror tmp > $@
