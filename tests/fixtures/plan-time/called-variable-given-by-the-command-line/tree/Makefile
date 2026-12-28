greet = hello $(1)
WHO = alice
DEFAULTED ?= dear $(1)

out.txt:
	echo $(call greet,$(WHO)) $(WHO) $(call WHO) > $@
	echo $(call DEFAULTED,$(WHO)) $(call NOBODY,x) >> $@
