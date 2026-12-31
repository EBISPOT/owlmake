#!/bin/sh
# The classes an ontology declares, one a line.
grep -o "Declaration(Class(<[^>]*>))" "$1" | sort -u
