#!/bin/zsh
# Creates a self-signed code-signing certificate, "Stalker Local Development", in the
# login keychain. A stable signature lets macOS keep Screen Recording, Microphone and
# Input Monitoring permissions across rebuilds (ad hoc signatures change every build).
# The certificate is not marked as trusted and only signs this app. To remove it:
# Keychain Access → login → My Certificates → "Stalker Local Development" → Delete.
set -euo pipefail

if [[ $EUID -eq 0 ]]; then
    print -u2 "No uses sudo: el certificado va en el llavero de tu usuario."
    exit 1
fi

name="Stalker Local Development"
if security find-identity -p codesigning | grep -q "$name"; then
    print "Ya existe: $name"
    exit 0
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cat > "$work/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
# Always the system LibreSSL: OpenSSL 3 (conda, Homebrew) writes PKCS#12 with AES/SHA-256,
# which the macOS keychain rejects as "MAC verification failed".
ssl=/usr/bin/openssl
"$ssl" req -new -newkey rsa:2048 -nodes -x509 -days 3650 -config "$work/cert.cnf" \
    -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
"$ssl" pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" -out "$work/identity.p12" \
    -passout pass:stalker -name "$name" -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1
security import "$work/identity.p12" -k "$HOME/Library/Keychains/login.keychain-db" -P stalker -T /usr/bin/codesign
print "Listo. Ahora: zsh scripts/build-app.sh"
