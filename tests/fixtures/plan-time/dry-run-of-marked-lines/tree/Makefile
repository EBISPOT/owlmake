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

out.txt:
	@echo "$(NAME)" > $@
	@test -n "$(NAME)" && echo and $(NAME) >> $@
