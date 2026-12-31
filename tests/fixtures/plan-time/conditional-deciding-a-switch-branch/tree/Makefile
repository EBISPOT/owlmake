FRESH = true
ifdef WHO
MSG = for $(WHO)
endif
ifeq ($(FRESH),true)
out.txt:
	echo "fresh $(MSG)" > $@
else
out.txt:
	echo "kept $(MSG)" > $@
endif
