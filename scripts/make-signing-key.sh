#!/bin/bash
# Make the key every release of Found is signed with. Once is enough: an
# installed Found only takes updates signed with the same key, so a new key
# means that everybody has to install Found by hand again. Back up the folder.
set -euo pipefail
folder="${FOUND_SIGNING:-$HOME/Library/Application Support/Found Signing}"
keychain="$folder/found-signing.keychain-db"
if [[ -e "$folder" ]]; then
    echo "There already is a key in $folder" >&2
    exit 1
fi
umask 077
mkdir -p "$folder"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/request" <<END
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = Found
[use]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
END
/usr/bin/openssl rand -hex 24 | tr -d '\n' > "$folder/password"
password=$(< "$folder/password")
/usr/bin/openssl req -x509 -newkey rsa:3072 -nodes -days 10950 -config "$work/request" \
    -keyout "$work/key.pem" -out "$work/certificate.pem" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/certificate.pem" \
    -out "$work/key.p12" -passout "pass:$password"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings "$keychain"
security import "$work/key.p12" -k "$keychain" -P "$password" -T /usr/bin/codesign > /dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" > /dev/null
/usr/bin/openssl x509 -in "$work/certificate.pem" -noout -fingerprint -sha1 |
    cut -d= -f2 | tr -d ':\n' | tr A-F a-f > "$folder/fingerprint"
cat > "$folder/README.txt" <<END
This folder is what makes a release of Found real. An installed Found only takes
updates signed with this key. Keep a copy somewhere safe and show it to nobody:
whoever has it can sign an app that every Found accepts as an update.
END
echo "Made $folder"
echo "Its fingerprint, for SIGNER in app/src/update/feed.rs: $(< "$folder/fingerprint")"
