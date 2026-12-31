#!/bin/bash
# fx.sh OM NAME... : plan a fixture's tree, take the Makefile out, lay the world over it, build, compare with what make recorded
OM=$1; shift; F=/home/user/owlmake/tests/fixtures/plan-time
for n in "$@"; do w=$(mktemp -d); cp -Rp $F/$n/tree $w/t; cd $w/t
 $OM make --plan-only --regenerate >/dev/null 2>$w/err || { echo "$n: NO PLAN $(grep Error $w/err | cut -c1-400)"; continue; }
 find . -name Makefile -o -name '*.mk' | xargs -r rm; [ -d $F/$n/world ] && sleep 0.05 && cp -R $F/$n/world/. .
 a=(); e=(); [ -f $F/$n/build-args ] && while IFS= read -r l; do case "$l" in "env "*) e+=("${l#env }");; ?*) a+=("$l");; esac; done < $F/$n/build-args
 t=out.txt; [ -f $F/$n/targets ] && t=$(tr '\n' ' ' < $F/$n/targets)
 env "${e[@]}" $OM make $t "${a[@]}" >$w/log 2>&1; x=$?
 bad=0; for f in $(cd $F/$n/expect && find . -type f); do cmp -s $F/$n/expect/$f $f || { bad=1; echo "$n: $f differs"; diff $F/$n/expect/$f $f 2>&1 | head -5; }; done
 d=$(diff <(find . -type f ! -name '*owlmake.yaml' | sed 's|^\./||' | LC_ALL=C sort) <(grep -v 'Makefile$\|\.mk$' $F/$n/expect-left)); [ -n "$d" ] && { bad=1; echo "$n: files left: $d"; }
 [ $bad = 0 ] && echo "$n: ok ($x)" || { echo "$n: BAD ($x)"; grep -i error $w/log | tail -3 | cut -c1-300; }
 [ -f $F/$n/refused-args ] && while IFS= read -r l; do g=${l%% :: *}; env $(echo "$g" | grep -o 'env [^;]*' | sed 's/env //') $OM make $t $(echo "$g" | grep -v '^env') 2>&1 | grep Error | cut -c1-200; done < $F/$n/refused-args
done
