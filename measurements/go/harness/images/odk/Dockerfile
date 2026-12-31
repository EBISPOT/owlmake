FROM obolibrary/odkfull:v1.6.1
COPY keep-ca.crt /usr/local/share/ca-certificates/keep-ca.crt
# the CA of the keeping proxy, for curl/wget, Java and Python's requests; and the proxy for Java
RUN update-ca-certificates >/dev/null 2>&1; \
    keytool -importcert -noprompt -alias keep -file /usr/local/share/ca-certificates/keep-ca.crt -keystore /etc/ssl/certs/java/cacerts -storepass changeit 2>/dev/null || true; \
    for f in $(python3 -c 'import certifi;print(certifi.where())' 2>/dev/null); do cat /usr/local/share/ca-certificates/keep-ca.crt >> $f; done; \
    N=$(dirname $(dirname $(readlink -f $(which java))))/conf/net.properties; \
    printf 'http.proxyHost=127.0.0.1\nhttp.proxyPort=8099\nhttps.proxyHost=127.0.0.1\nhttps.proxyPort=8099\n' >> $N
