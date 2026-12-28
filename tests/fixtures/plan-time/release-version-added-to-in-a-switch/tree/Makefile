FAST = false
VERSION ?= 1
ifeq ($(FAST),true)
VERSION += fast
else
VERSION += slow
endif
VERSION += rc

out.txt:
	echo "$(VERSION)" > $@
