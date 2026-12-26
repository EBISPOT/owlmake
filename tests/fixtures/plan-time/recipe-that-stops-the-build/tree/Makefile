out.txt:
	echo begun > begun.txt
	$(if $(NAME),,$(error NAME is needed to make $@))echo "$(NAME)" > $@

release.txt:
	$(error $@ is made by hand)
