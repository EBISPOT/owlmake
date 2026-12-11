FRESH = true
ifeq ($(FRESH),true)
out.txt:
	echo fresh > $@
else
ifdef WHO
out.txt:
	echo "kept for $(WHO)" > $@
else
out.txt:
	echo kept > $@
endif
endif
