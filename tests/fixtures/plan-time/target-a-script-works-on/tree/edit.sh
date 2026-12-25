#!/bin/sh
sed 's/^)$/) # edited/' "$1.t.ofn" > "$1.new" && mv "$1.new" "$1.t.ofn"
