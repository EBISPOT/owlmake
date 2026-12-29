#!/bin/bash
# start the caching proxy if it is not running
pgrep -f "/home/user/uberon-work/proxy/cache_addon.py" >/dev/null && exit 0
cd /home/user/uberon-work/proxy
PROXY_CACHE=/home/user/uberon-work/proxy/cache setsid nohup venv/bin/mitmdump -q --mode upstream:http://127.0.0.1:33789 --listen-host 0.0.0.0 --listen-port 8899 --set confdir=/home/user/uberon-work/proxy/conf --set ssl_verify_upstream_trusted_ca=/root/.ccr/ca-bundle.crt --set connection_strategy=lazy -s /home/user/uberon-work/proxy/cache_addon.py > mitm.log 2>&1 < /dev/null &
