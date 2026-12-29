FROM odk-replay:v1.6
RUN rm -rf /tools /usr/local/share/swi-prolog && rm -f /usr/bin/make /usr/bin/gmake /usr/bin/curl /usr/bin/wget /usr/bin/rsync $(which babelon runoak fastobo-validator tsvalid dosdp simple_pattern_tester.py jq sssom semsql relation-graph 2>/dev/null)
ENV PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
