#!/bin/sh
# Make what the words name, and keep what is said.
exec make "$@" >> said.txt
