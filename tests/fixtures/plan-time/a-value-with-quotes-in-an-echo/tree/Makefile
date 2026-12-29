# A value with quotes of its own. In the quoted text of an `echo` the shell reads them as the
# end of its quotes and the start of the next, and as a word of its own as the quotes of it.
RELEASE = "Unknown"
KIND = plain text
PREFIXES = "PREFIX a:  <http://a>" more

out.txt: in.txt
	echo "Made by $(RELEASE), of $(KIND)" > $@
	echo $(RELEASE) >> $@
	@echo "$(KIND)" >> $@
	echo $(PREFIXES) >> $@
