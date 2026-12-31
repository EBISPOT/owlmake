#!/bin/sh
sed 's/^)$/# generated\n)/' a.ofn > "$1"
