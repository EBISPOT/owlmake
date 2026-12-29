#!/bin/bash
# run_line.sh SIDE CASE [--on TREE] [--prep SCRIPT] LINE
# SIDE: odk | om.  Copies the pristine tree (or TREE) to trees/CASE.SIDE, which must not exist
# yet, runs LINE by bash in src/ontology of a fresh container, and writes
# results/CASE.SIDE.{before,after,log,meta}.
set -u
W=/home/user/uberon-work; SIDE=$1; CASE=$2; shift 2
FROM=$W/pristine; [ "$SIDE" = om ] && FROM=$W/pristine-om
[ "$1" = --on ] && { FROM=$2; shift 2; }
PREP=; [ "$1" = --prep ] && { PREP=$2; shift 2; }
LINE=$1; T=$W/trees/$CASE.$SIDE; R=$W/results/$CASE.$SIDE
[ -e "$T" ] && { echo "$T is there already: give the case another name"; exit 9; }
[ $(df --output=avail -m / | tail -1) -gt 3000 ] || { echo "less than 3 GB of disk"; exit 8; }
# the tree is an overlay over FROM: what the line writes lands in T.up, and FROM is never written
mkdir -p "$T" "$T.up" "$T.wk" && mount -t overlay overlay -o lowerdir="$FROM",upperdir="$T.up",workdir="$T.wk" "$T" || exit 7
[ -n "$PREP" ] && (cd "$T" && bash "$PREP") > "$R.prep" 2>&1
python3 $W/bin/snap.py "$T" "$R.before"
[ "$SIDE" = odk ] && IMG=${ODK_IMG:-odk17ca} || IMG=ombare
BIN=${OM_BIN:-$W/om/om}; V=(); [ "$SIDE" = om ] && V=(-v "$BIN:/usr/local/bin/om:ro") && sha256sum "$BIN" > "$R.binary"
N=uberon-$CASE-$SIDE
E=(-e http_proxy=http://172.17.0.1:8899 -e https_proxy=http://172.17.0.1:8899 -e REQUESTS_CA_BUNDLE=/etc/ssl/certs/ca-certificates.crt -e SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt)
S=$(date +%s)
CID=$(docker run -d --name "$N" "${E[@]}" ${EXTRA_ENV:-} "${V[@]}" -v "$T:/work" -w /work/src/ontology $IMG bash -c "$LINE")
CG=/sys/fs/cgroup/memory/docker/$CID
PEAK=0; DISK=999999
while [ "$(docker inspect -f '{{.State.Running}}' "$N" 2>/dev/null)" = true ]; do
  M=$(awk '$1=="total_rss"||$1=="total_swap"{s+=$2} END{printf "%d",s}' "$CG/memory.stat" 2>/dev/null); M=${M:-0}; [ $M -gt $PEAK ] && PEAK=$M; A=$(df --output=avail -m / | tail -1); [ $A -lt $DISK ] && DISK=$A
  sleep 1
done
T1=$(date +%s)
X=$(docker inspect -f '{{.State.ExitCode}}' "$N"); OOM=$(docker inspect -f '{{.State.OOMKilled}}' "$N"); docker logs "$N" > "$R.log" 2>&1; docker rm "$N" >/dev/null
python3 $W/bin/snap.py "$T" "$R.after"
echo "exit=$X oom=$OOM seconds=$((T1-S)) least_disk_mb=$DISK peak_gb=$(awk -v p=$PEAK 'BEGIN{printf "%.1f",p/1073741824}') start=$(date -u -d @$S +%FT%TZ) line=$LINE" | tee "$R.meta"
