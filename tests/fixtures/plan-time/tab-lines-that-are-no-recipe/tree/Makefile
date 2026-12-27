FAST = false
	# A comment, and lines of the configuration that are set in.
ifeq (a,a)
	NAME = plain
	ifeq ($(FAST),true)
		NAME = fast
	endif
	export NAME
endif

out.txt:
	echo "$(NAME) $$NAME" > $@
