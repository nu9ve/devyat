#!/bin/zsh
# Una release de Stalker para la Mac (nu9ve/core docs/practices.md §2.2): compila desde un commit limpio, firma con
# Developer ID, notariza y deja en releases/ el .dmg, su .sha256 y stalker-<versión>-macos.json. No publica.
#   zsh scripts/release.sh --check   # qué falta, sin red
#   zsh scripts/release.sh
# Una vez por Mac: el certificado «Developer ID Application» y el perfil de notarytool
#   xcrun notarytool store-credentials nu9ve-notary --apple-id … --team-id …
# STALKER_NOTARY_PROFILE y STALKER_SIGNING_IDENTITY eligen otros. Nunca sobrescribe una versión.
# Publicar es aparte y sólo cuando el usuario lo pide, con el repo ya abierto: vendor/nu9ve-core/scripts/nu9ve_release.py.
set -euo pipefail
cd "${0:A:h:h}"
[[ -z "${1:-}" || "$1" == --check ]] || { print -u2 "Uso: zsh scripts/release.sh [--check]"; exit 64 }
version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' packaging/Info.plist)"
identity="${STALKER_SIGNING_IDENTITY:-}"
missing=0
need() { print -u2 "Falta: $1"; missing=1 }
[[ -z "$(git status --porcelain)" ]] || need "guardar los cambios en un commit"
[[ -n "$identity" ]] || security find-identity -v -p codesigning | grep -q "Developer ID Application" || need "un certificado Developer ID Application en el llavero"
[[ ! -e "releases/stalker-$version-macos.json" ]] || need "subir la versión: la $version ya está en releases/"
(( missing == 0 )) || exit 1
[[ "${1:-}" != --check ]] || { print "Listo para hacer la $version."; exit 0 }
zsh scripts/build-app.sh
args=()
[[ -n "$identity" ]] && args=(--identity "$identity")
python3 -I vendor/nu9ve-core/scripts/nu9ve_sign.py release dist/Stalker.app --product stalker \
    --profile "${STALKER_NOTARY_PROFILE:-nu9ve-notary}" --out releases \
    --inner Contents/MacOS/stalker-session --inner Contents/MacOS/nu9ve \
    --team-requirement Contents/MacOS/nu9ve --entitlements packaging/Stalker.entitlements $args
