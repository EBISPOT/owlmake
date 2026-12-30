#!/bin/sh
# Make what the words name, two files at a time.
exec make -j2 "$@"
