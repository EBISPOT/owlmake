echo "$1" >> checked.txt
grep -n bad $1
true
