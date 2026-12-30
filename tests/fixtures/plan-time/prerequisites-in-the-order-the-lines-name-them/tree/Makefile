# What a target needs is made in the order its lines name it, an order-only one among the
# others. The line with the recipe comes first, and a pattern rule before the target's own
# lines. A name given as both is a normal one, and `$^` has it where it is given first.
out.txt: one.txt a.made b.txt
	cat one.txt a.made b.txt runs.txt > $@

one.txt: s1 | x1
one.txt: s2 | x2
one.txt: s3 x4
	echo "$@ from $^, after $|" > $@
one.txt: s4 x2 | x4 x3

%.made: %.in | x5
	echo "$@ from $^, after $|, the first $<" > $@
a.made: s5 | x6
a.made: x5 s6

# A line for the first of a group stands before the line of the group.
b.txt: s7 | x7
b.txt c.txt &: s8 | x8
	echo "$@ from $^, after $|" | tee b.txt > c.txt
c.txt: s9 | x9

s1 s2 s3 s4 s5 s6 s7 s8 s9 x1 x2 x3 x4 x5 x6 x7 x8 x9 a.in:
	echo $@ >> runs.txt
	echo $@ > $@
