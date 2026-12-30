# A module is what its recipe leaves of it: one whose recipe only prints a line is the file the
# repository holds, however new its mirror is.
IMPORTS = a

out.txt:
	touch -d '1 minute ago' imports/a_import.owl
	$(MAKE) imports/a_import.owl
	cat imports/a_import.owl > $@

imports/a_import.owl: mirror/a.owl
	@echo the committed $@ is used
