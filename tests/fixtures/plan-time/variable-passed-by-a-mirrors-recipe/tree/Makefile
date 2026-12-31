# The recipe of a mirror, which owlmake makes with an engine of its own, assigns what
# another recipe reads.
ONT = tiny
IMPORTS = ro
IMPORT_FILES = $(patsubst %, imports/%_import.owl, $(IMPORTS))

out.txt:
	echo "from $(FROM)" > $@

mirror/ro.owl:
	mkdir -p mirror
	$(eval FROM := ro-source.ofn)
	robot convert -i $(FROM) -o $@

imports/ro_import.owl: mirror/ro.owl imports/ro_terms.txt
	robot extract -i $< -T imports/ro_terms.txt --method BOT -o $@
