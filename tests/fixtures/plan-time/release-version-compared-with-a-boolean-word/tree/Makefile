# The version is compared with `true`, and is no switch for that: a run may give it any value
# that is not that text only where the configuration does.
VERSION ?= 1.0
ifeq ($(VERSION),true)
G = yes
else
G = no
endif

out.txt:
	echo "$(G) $(VERSION)" > $@
