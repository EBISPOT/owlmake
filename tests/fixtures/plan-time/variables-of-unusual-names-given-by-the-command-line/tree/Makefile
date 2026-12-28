# A command line gives a variable its value whatever line assigns it.
N = NAME
$(N) = one
define $(N)_B
two
endef
override = three
override $(N)_C = four
out.txt:
	echo "$(NAME) $(NAME_B) $(override) $(NAME_C)" > $@
