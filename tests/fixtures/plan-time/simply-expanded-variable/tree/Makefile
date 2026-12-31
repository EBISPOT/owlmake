X := a$$b
Y := $(X)c
X += d$$e
Z = $(Y)
F := <$$1>
V := $$v
out.txt:
	echo '$(X) $(Y) $(Z) $(call F,x)' > $@
	v=shell; echo "$(V)" >> $@
