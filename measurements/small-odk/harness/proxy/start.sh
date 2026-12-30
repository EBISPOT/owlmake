#!/bin/bash
# start the caching proxy if it is not running; $1 is the machine's own proxy
W=/home/user/small-odk/proxy
[ -f $W/pid ] && kill -0 $(cat $W/pid) 2>/dev/null && exit 0
cd $W
PROXY_CACHE=$W/cache setsid nohup ../proxyvenv/bin/mitmdump -q --mode upstream:${1:-$HTTPS_PROXY} --listen-host 0.0.0.0 --listen-port 8899 --set confdir=$W/conf --set ssl_verify_upstream_trusted_ca=/root/.ccr/ca-bundle.crt --set connection_strategy=lazy -s $W/cache_addon.py > mitm.log 2>&1 < /dev/null &
echo $! > $W/pid
