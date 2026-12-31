IMP = true
RELEASEDIR = release
MAIN_FILES = rel.txt rel-base.txt
CLEANFILES = $(MAIN_FILES) tmp/merged.txt

ifeq ($(IMP),true)
module.txt:
	echo fresh > $@
else
module.txt:
	echo kept > $@
endif

tmp/merged.txt: edit.txt module.txt
	mkdir -p tmp
	cat edit.txt module.txt > $@

rel.txt: tmp/merged.txt
	cp tmp/merged.txt $@

rel-base.txt: edit.txt
	cp edit.txt $@

test:
	echo tested > test.log

all_assets: $(MAIN_FILES)

all_odk: test all_assets

prepare_release: all_odk
	$(MAKE) copy_release_files
	rm -f $(CLEANFILES)
	@echo "Release files are now in $(RELEASEDIR)"

prepare_release_fast:
	$(MAKE) prepare_release IMP=false

copy_release_files:
	mkdir -p $(RELEASEDIR)
	rsync -R $(MAIN_FILES) $(RELEASEDIR)

.PHONY: test all_assets all_odk prepare_release prepare_release_fast copy_release_files
