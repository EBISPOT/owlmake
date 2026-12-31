# `make -n` prints a line without what the recipe marks it with: `@`, `-` and `+`, each as it
# is written or as a variable gives it.
NAME = world
AT = @
SAY = @echo said by $(NAME)

.PHONY: all
all: out.txt
	@echo $(NAME)
	@ echo $$((1 + 1)) > two.txt
	-@echo may fail $(NAME)
	@-echo may fail too $(NAME)
	$(AT)echo by a variable $(NAME)
	$(SAY)
	@if [ -n "$(NAME)" ]; then echo $(NAME) >> kept.txt; fi
	-cp out.txt copy.txt
	@-test -f absent.txt && echo $(NAME) is there
	cp out.txt other.txt || true
	cd . && make tidy

# A make that a line names by its name is started by that line, and by no run that prints it.
.PHONY: tidy
tidy:
	echo tidy >> kept.txt

out.txt:
	@echo $(NAME) > $@
	@test -n "$(NAME)" && echo and $(NAME) >> $@
