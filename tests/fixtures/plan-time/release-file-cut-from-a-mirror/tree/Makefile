# A release file made from a file that is cut from a mirror. When what the mirror is made
# from is newer, the mirror, the file cut from it and the release file are made again.
ONT = x
SRC = x-edit.ofn
MIR = true
IMP = true
IMPORTS = a
RELEASE_ASSETS = $(ONT).owl

out.txt:
	$(MAKE) $(ONT).owl
	echo "# up to date" >> runs.txt
	$(MAKE) $(ONT).owl
	echo "# newer upstream" >> runs.txt
	touch -d '3 minutes ago' mirror/a.owl
	touch -d '2 minutes ago' cut.txt
	touch -d '1 minute ago' $(ONT).owl
	$(MAKE) $(ONT).owl
	cp runs.txt $@

$(ONT).owl: $(SRC) cut.txt
	cat $^ > $@
	echo made $@ >> runs.txt

cut.txt: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt

ifeq ($(IMP),true)
imports/a_import.owl: mirror/a.owl
	cat $< > $@
	echo made $@ >> runs.txt
endif

ifeq ($(MIR),true)
mirror/a.owl: upstream/a.ofn
	cat $< > $@
	echo made $@ >> runs.txt
endif
