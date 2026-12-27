# In what a function is given a `#` opens no comment and the backslash before one stays,
# whichever text a choice takes. What a command prints there is text where a variable or
# a recipe takes it, and is read as the text of an assignment in an `$(eval …)`: a `\#`
# is a `#`, a `$$` is a `$`, and a `#` opens a comment.

tag = <$(1)>
TAKEN := $(if x,a \# b,c)
LEFT := $(if ,a,c # d)
OR := $(or ,a \# b)
AND := $(and x,\# y)
JOINED := $(join a\#,b#)
CALLED := $(call tag,a \# b)
EACH := $(foreach n,1 2,$(n)\#)
ASKED := $(if $(shell cat flag.txt),a \# b,c # d)
GIVEN := $(if $(shell cat words.txt),$(shell cat hash.txt),no)
BY_COMMAND := $(or $(shell printf '%s' 'x\#y'),no)

out.txt:
	printf '%s\n' '[$(TAKEN)] [$(LEFT)] [$(OR)] [$(AND)] [$(JOINED)]' > $@
	printf '%s\n' '[$(CALLED)] [$(EACH)] [$(ASKED)] [$(GIVEN)] [$(BY_COMMAND)]' >> $@
	printf '%s\n' '[$(or $(shell cat flag.txt),$(shell cat hash.txt))]' >> $@

evaluated.txt:
	$(eval ALONE := $(if $(shell cat words.txt),$(shell cat hash.txt),no))
	$(eval AFTER := a $(or $(shell cat flag.txt),$(shell cat dollar.txt)))
	$(eval BETWEEN := a $(if $(shell cat words.txt),$(shell cat hash.txt)) z)
	$(eval ENDED := a $(and $(shell cat words.txt),$(shell cat comment.txt)))
	printf '%s\n' '[$(ALONE)] [$(AFTER)] [$(BETWEEN)] [$(ENDED)]' > $@
