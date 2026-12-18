#!/bin/sh
# Makes the signed files the tests of `fdroid` read: a tiny repository in two states
# (index-1.json at timestamp 1000; index-2.json at 2000, with diff-1000.json between
# them), each state's entry.jar, and the fingerprint they are signed under.
#
#   entry-1.jar  signed the way F-Droid's server signs (apksigner's layout: the
#                signature is over the .SF file itself, no signed attributes),
#                stored without compression so that a test can change a byte of it
#   entry-2.jar  signed with Java's jarsigner (signed attributes, SHA-384 by default)
#   other.jar    entry-1's content signed with another key
#
# The key is made here and thrown away: nothing but these tests trusts it. Needs
# openssl, zip, python3 and a JDK (keytool, jarsigner). Run it in this folder.
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# index-2.json is index-1.json with the list of changes laid over it (RFC 7386).
python3 - <<'PY'
import json
def merge(target, patch):
    if not isinstance(patch, dict):
        return patch
    if not isinstance(target, dict):
        target = {}
    for key, value in patch.items():
        if value is None:
            target.pop(key, None)
        else:
            target[key] = merge(target.get(key), value)
    return target
whole = merge(json.load(open("index-1.json")), json.load(open("diff-1000.json")))
json.dump(whole, open("index-2.json", "w"), ensure_ascii=False, indent=1)
PY

sha() { sha256sum "$1" | cut -c1-64; }
size() { wc -c < "$1" | tr -d ' '; }
b64() { openssl dgst -sha256 -binary "$1" | openssl base64; }

key() { # key <name>: a throwaway RSA key and its self-signed certificate
    openssl req -x509 -newkey rsa:2048 -nodes -days 36500 -subj "/CN=Crumpet Fetch test repository $1" \
        -keyout "$work/$1.key" -out "$work/$1.pem" 2>/dev/null
}
key test
key other
openssl x509 -in "$work/test.pem" -outform DER | sha256sum | cut -c1-64 > fingerprint.txt

# sign <jar> <key>: the entry.json in $work/entry.json, signed as apksigner lays it out.
sign() {
    d="$work/jar"; rm -rf "$d"; mkdir -p "$d/META-INF"
    cp "$work/entry.json" "$d/entry.json"
    printf 'Manifest-Version: 1.0\r\n\r\nName: entry.json\r\nSHA-256-Digest: %s\r\n\r\n' "$(b64 "$d/entry.json")" > "$d/META-INF/MANIFEST.MF"
    printf 'Name: entry.json\r\nSHA-256-Digest: %s\r\n\r\n' "$(b64 "$d/entry.json")" > "$work/section"
    printf 'Signature-Version: 1.0\r\nCreated-By: 1.0 (Android)\r\nSHA-256-Digest-Manifest: %s\r\n\r\nName: entry.json\r\nSHA-256-Digest: %s\r\n\r\n' \
        "$(b64 "$d/META-INF/MANIFEST.MF")" "$(b64 "$work/section")" > "$d/META-INF/TEST.SF"
    openssl smime -sign -binary -noattr -md sha256 -outform DER -signer "$work/$2.pem" -inkey "$work/$2.key" \
        -in "$d/META-INF/TEST.SF" -out "$d/META-INF/TEST.RSA"
    rm -f "$1"
    (cd "$d" && zip -q -X -0 "$OLDPWD/$1" entry.json META-INF/MANIFEST.MF META-INF/TEST.SF META-INF/TEST.RSA)
}

cat > "$work/entry.json" <<JSON
{"timestamp": 1000, "version": 30000, "maxAge": 14,
 "index": {"name": "/index-v2.json", "sha256": "$(sha index-1.json)", "size": $(size index-1.json), "numPackages": 4},
 "diffs": {}}
JSON
sign entry-1.jar test
sign other.jar other

cat > "$work/entry.json" <<JSON
{"timestamp": 2000, "version": 30000, "maxAge": 14,
 "index": {"name": "/index-v2.json", "sha256": "$(sha index-2.json)", "size": $(size index-2.json), "numPackages": 4},
 "diffs": {"1000": {"name": "/diff/1000.json", "sha256": "$(sha diff-1000.json)", "size": $(size diff-1000.json), "numPackages": 3}}}
JSON
openssl pkcs12 -export -inkey "$work/test.key" -in "$work/test.pem" -name test -passout pass:testtest -out "$work/test.p12"
rm -f entry-2.jar
(cd "$work" && zip -q -X entry-2.jar entry.json)
jarsigner -keystore "$work/test.p12" -storetype PKCS12 -storepass testtest -sigfile TEST "$work/entry-2.jar" test >/dev/null
cp "$work/entry-2.jar" entry-2.jar
echo "fingerprint $(cat fingerprint.txt)"
