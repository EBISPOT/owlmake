#!/bin/bash
# again.sh REPO CASE CMD: run CMD in the image of the repository's ODK, over the tree CASE.odk left; what it writes is in scratch/REPO
W=/home/user/small-odk; R=$1 C=$2; D=$W/scratch/$R; mkdir -p $D/{up,wk,t}; mountpoint -q $D/t || mount -t overlay overlay -o lowerdir=$W/trees/$R/$C.odk.up:$(realpath $W/prist/$R),upperdir=$D/up,workdir=$D/wk $D/t
P=http://172.17.0.1:8899; docker run --rm -e ROBOT_PLUGINS_DIRECTORY=${PLUG:-/tools/robot-plugins} -e http_proxy=$P -e https_proxy=$P -v $D/t:/work -w /work/$(cat $W/prist/$R.dir) $(cat $W/prist/$R.image) bash -c "$3"
