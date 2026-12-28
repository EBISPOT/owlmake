# The text of VERSION refers to TODAY, so it is defined, whatever TODAY is. Nothing gives
# that a value but a run.
VERSION = $(TODAY)

ifdef VERSION
RELEASE = release $(VERSION)
endif

out.txt:
	echo "$(RELEASE)." > $@
	$(MAKE) sub.txt VERSION=3
	cat sub.txt >> $@

sub.txt:
	echo "$(RELEASE)." > $@
