import itertools
i=0
for g in [None,"V = g"]:
  for own in ["V ?= a","private V ?= a","export V ?= a","override V ?= a"]:
    for mod in ["","private ","override ","export "]:
      for op in ["=",":=","?=","+="]:
        for order in (0,1):
          l=[f"o%.txt: {mod}V {op} b", f"out.txt: {own}"]
          if order: l.reverse()
          print(f"=== q{i}\n--- Makefile"); i+=1
          if g: print(g)
          print("\n".join(l)); print('all: out.txt\n%.txt:\n\techo "$@ [$(V)][$$V]" >> log; echo x > $@\nsub:\n\t$(MAKE) out.txt V=r')
          print("--- runs\nout.txt\nV=r out.txt\nsub\nenv:V=e out.txt")
