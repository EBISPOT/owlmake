FROM obolibrary/odkfull:v1.6.1
COPY ca.crt /usr/local/share/ca-certificates/measure.crt
RUN update-ca-certificates && (keytool -importcert -noprompt -alias measure -file /usr/local/share/ca-certificates/measure.crt -keystore /etc/ssl/certs/java/cacerts -storepass changeit || true) && for c in $(find / -xdev -name cacert.pem -path '*certifi*'); do cat /usr/local/share/ca-certificates/measure.crt >> $c; done && for n in /etc/java-*-openjdk/net.properties; do printf '\nhttp.proxyHost=172.17.0.1\nhttp.proxyPort=8899\nhttps.proxyHost=172.17.0.1\nhttps.proxyPort=8899\n' >> $n; done
