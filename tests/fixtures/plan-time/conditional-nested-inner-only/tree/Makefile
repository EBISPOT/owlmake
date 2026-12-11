ifdef WHO
ifeq ($(HOW),loud)
MSG = HELLO $(WHO)
else
MSG = hello $(WHO)
endif
else
MSG = nobody
endif
out.txt:
	echo "$(MSG)" > $@
