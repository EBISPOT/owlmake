#!/bin/sh
# How many classes an ontology declares.
grep -c "Declaration(Class(" "$1"
