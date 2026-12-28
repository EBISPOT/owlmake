# A configuration that names no version asks whether the run does.
VERSION ?=

out.txt:
	echo build $(if $(VERSION),--version $(VERSION),--no-version) > $@
