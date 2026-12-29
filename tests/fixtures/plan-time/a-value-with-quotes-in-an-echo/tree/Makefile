# A value with quotes of its own, in the quoted text of an `echo`: the shell reads the quotes
# of the value as the end of its own and the start of the next.
RELEASE = "Unknown"
KIND = plain text

out.txt: in.txt
	echo "Made by $(RELEASE), of $(KIND)" > $@
	echo $(RELEASE) >> $@
	@echo "$(KIND)" >> $@
