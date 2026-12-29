FROM obolibrary/odklite:v1.6.1
COPY ca.crt /usr/local/share/ca-certificates/measure.crt
RUN update-ca-certificates && (keytool -importcert -noprompt -alias measure -file /usr/local/share/ca-certificates/measure.crt -keystore /etc/ssl/certs/java/cacerts -storepass changeit || true) && cat /usr/local/share/ca-certificates/measure.crt >> /usr/local/lib/python3.12/dist-packages/certifi/cacert.pem && printf '\nhttp.proxyHost=172.17.0.1\nhttp.proxyPort=8899\nhttps.proxyHost=172.17.0.1\nhttps.proxyPort=8899\n' >> /etc/java-11-openjdk/net.properties
