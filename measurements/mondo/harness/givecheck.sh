#!/bin/bash
# givecheck.sh OM FIXTURE: for each capture its plan says a command line may give, make and om (from the plan alone) under NAME=gi-ven, compared
om=$1; d=$2; S=/home/user/mondo/scratch/gc; f=/home/user/owlmake/tests/fixtures/plan-time/$d; w=$S/$d; rm -rf $w; mkdir -p $w; cp -r $f/tree $w/p
[ -e $f/refused ] || [ -e $f/robot ] && exit; cd $w/p; $om make --regenerate --plan-only > ../plan.log 2>&1 || exit
names=$(python3 - <<'P'
import re
t=open('owlmake.yaml').read(); out=[]
for m in re.finditer(r'^- name: (\S+)\n((?:  .*\n)*)',t,re.M):
    if 'given_by_command_line: true' in m.group(2): out.append(m.group(1).strip('"'))
print(' '.join(out))
P
); [ -z "$names" ] && exit
targets=$(cat $f/targets 2>/dev/null || echo out.txt); [ -e $f/no-build ] && { echo "$d: no-build ($names)"; exit; }
for n in $names; do for side in m o; do rm -rf $w/$side; cp -r $f/tree $w/$side; [ -d $f/world ] && cp -r $f/world/. $w/$side/; done
  (cd $w/m; timeout 60 make -s $targets "$n=gi-ven" > ../m.log 2>&1; echo $? > ../m.exit)
  (cd $w/o; cp $w/p/owlmake.yaml .; find . -name '?akefile*' -o -name '*.mk' | xargs rm -f; timeout 60 $om make $targets "$n=gi-ven" > ../o.log 2>&1; echo $? > ../o.exit)
  r=$(diff -rq $w/m $w/o 2>&1 | grep -vE 'Only in .*(akefile|\.mk)|owlmake.yaml|\.owlmake' | sed "s#$w/##g" | head -3 | tr '\n' ' ')
  a=$(cat $w/m.exit) b=$(cat $w/o.exit); [ -z "$r" ] && { [ $a = $b ] || { [ $a != 0 ] && [ $b != 0 ]; }; } && echo "$d $n: same (exit $a/$b)" || echo "$d $n: DIFFERENT exit $a/$b $r $(grep -m1 Error $w/o.log | cut -c1-200)"; done
