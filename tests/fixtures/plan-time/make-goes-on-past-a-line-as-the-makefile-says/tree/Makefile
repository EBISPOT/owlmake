# The build gives every run of itself -i, so no line that fails ends a recipe.
MAKEFLAGS += -i
out.txt: fails.txt
	test -f nowhere
	case "$$MAKEFLAGS" in *i*) echo told > $@ ;; esac
	$(MAKE) beneath.txt
fails.txt:
	test -f nowhere && echo not reached > not-reached.txt
	echo reached > after-fails.txt
beneath.txt:
	test -f nowhere
	echo made > $@
