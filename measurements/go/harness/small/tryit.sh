#!/bin/bash
# tryit.sh CASE...  : each case is $S/t/CASE/{tree/,lines}; a line is `[env A=B ...] make ARGS`
S=/tmp/claude-0/s/884828799779/scratchpad
OM=${OM:-/home/user/owlmake/target/fast/om}
for c in "$@"; do
  d=$S/t/$c; w=$(mktemp -d); mkdir -p $w/bin
  printf '#!/bin/sh\nexec "%s" "$@"\n' "$OM" > $w/bin/robot; chmod +x $w/bin/robot
  cp -Rp $d/tree $w/plan
  if ! (cd $w/plan && $OM make --plan-only --regenerate >$w/plan.out 2>$w/plan.err); then echo "$c: NO PLAN: $(grep -v '^$' $w/plan.err | tail -3 | cut -c1-600)"; continue; fi
  cp $w/plan/owlmake.yaml $d/plan.yaml
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    rm -rf "${w:?}/a" "${w:?}/b"; cp -Rp $w/plan $w/a; cp -Rp $w/plan $w/b; rm $w/a/owlmake.yaml; rm -f $w/b/Makefile $w/b/*.mk
    (cd $w/a; PATH=$w/bin:$PATH; eval "$line") >$w/a.log 2>&1; ea=$?
    l2=$(printf '%s' "$line" | sed -E "s#(^|; |&& )((env )?([A-Za-z_]+=[^ ]* )*)make#\1\2$OM make#g")
    (cd $w/b; eval "$l2") >$w/b.log 2>&1; eb=$?
    df=$(cd $w; diff -r -x Makefile -x owlmake.yaml -x '*.mk' a b 2>&1 | head -${N:-6})
    [ $ea = 0 ] && xa=0 || xa=F; [ $eb = 0 ] && xb=0 || xb=F
    if [ $xa = $xb ] && [ -z "$df" ]; then echo "$c: ok    [$xa] $line"
    elif [ $xa = 0 ] && grep -q "takes no value\|refus\|written under\|was written\|cannot be given\|held to" $w/b.log && [ $xb = F ]; then echo "$c: REFUSED  $line :: $(grep -v '^$' $w/b.log | tail -2 | cut -c1-400)"
    else echo "$c: DIFF  make=$ea om=$eb $line"; echo "$df"; tail -2 $w/b.log | cut -c1-300; fi
  done < $d/lines
  rm -rf "${w:?}"
done
