FROM obolibrary/odkfull:v1.6
USER root
COPY replay.crt /usr/local/share/ca-certificates/replay.crt
RUN update-ca-certificates && \
 J=$(dirname $(dirname $(readlink -f $(which java)))) && (keytool -importcert -noprompt -alias replay -file /usr/local/share/ca-certificates/replay.crt -keystore $J/lib/security/cacerts -storepass changeit || true) && \
 N=$(find -L $J -name net.properties | head -1) && printf '\nhttp.proxyHost=172.17.0.1\nhttp.proxyPort=3128\nhttps.proxyHost=172.17.0.1\nhttps.proxyPort=3128\n' >> $N
