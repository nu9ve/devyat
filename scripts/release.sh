#!/bin/zsh
# Una release de devyat para la Mac (nu9ve/core docs/practices.md §2.2): compila desde un commit limpio, firma con
# Developer ID, notariza y deja en releases/ el .dmg, su .sha256 y devyat-<versión>-macos.json. No publica.
#   zsh scripts/release.sh --check   # qué falta, sin red
#   zsh scripts/release.sh
# Una vez por Mac: el certificado «Developer ID Application» y el perfil de notarytool
#   xcrun notarytool store-credentials nu9ve-notary --apple-id … --team-id …
# DEVYAT_NOTARY_PROFILE y DEVYAT_SIGNING_IDENTITY eligen otros. Nunca sobrescribe una versión.
# Publicar es aparte y sólo cuando el usuario lo pide, con el repo ya abierto: vendor/nu9ve-core/scripts/nu9ve_release.py.
set -euo pipefail
cd "${0:A:h:h}"
[[ -z "${1:-}" || "$1" == --check ]] || { print -u2 "Uso: zsh scripts/release.sh [--check]"; exit 64 }
version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' apps/mac/packaging/Info.plist)"
identity="${DEVYAT_SIGNING_IDENTITY:-}"
missing=0
need() { print -u2 "Falta: $1"; missing=1 }
[[ -z "$(git status --porcelain)" ]] || need "guardar los cambios en un commit"
[[ -n "$identity" ]] || security find-identity -v -p codesigning | grep -q "Developer ID Application" || need "un certificado Developer ID Application en el llavero"
[[ ! -e "releases/devyat-$version-macos.json" ]] || need "subir la versión: la $version ya está en releases/"
(( missing == 0 )) || exit 1
[[ "${1:-}" != --check ]] || { print "Listo para hacer la $version."; exit 0 }
zsh scripts/build-app.sh
args=()
[[ -n "$identity" ]] && args=(--identity "$identity")
python3 -I vendor/nu9ve-core/scripts/nu9ve_sign.py release dist/devyat.app --product devyat \
    --profile "${DEVYAT_NOTARY_PROFILE:-nu9ve-notary}" --out releases --window apps/mac/packaging/window \
    --inner Contents/MacOS/devyat-session --inner Contents/MacOS/nu9ve \
    --team-requirement Contents/MacOS/nu9ve --entitlements apps/mac/packaging/Devyat.entitlements $args
