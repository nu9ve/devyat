#!/bin/zsh
# Build, then install the latest devyat into ~/Applications so Spotlight/Raycast
# always open the current version. Quits a running copy gracefully first (a
# recording in progress is finished and saved, exactly like "Salir de devyat").
#   DEVYAT_INSTALL_DIR=/Applications zsh scripts/install.sh   # another folder
#   DEVYAT_NO_OPEN=1 zsh scripts/install.sh                   # do not relaunch
set -euo pipefail
cd "${0:A:h:h}"

bundle_id="app.nu9ve.devyat"
# The app until 2026-12-28, when it was called Stalker: for macOS it is another one. Its settings come along at the
# first launch (FormerData.swift); its permissions do not, and macOS asks for them again.
former_id="app.nu9ve.stalker"
target_dir="${DEVYAT_INSTALL_DIR:-$HOME/Applications}"
target="$target_dir/devyat.app"
former="$target_dir/Stalker.app"

# The certificate of the release when this Mac has it: macOS ties the permissions to the signature, and with the same
# one a build from source and the .dmg are the same app. Without it, build-app.sh chooses as always.
if [[ -z "${DEVYAT_SIGNING_IDENTITY:-}${NU9VE_SIGN_IDENTITY:-}" && "${DEVYAT_AD_HOC:-}" != "1" ]]; then
    distribution=("${(@f)$(security find-identity -v -p codesigning 2>/dev/null | awk '/"Developer ID Application:/ {print $2}')}")
    distribution=(${distribution:#})
    if (( ${#distribution} == 1 )); then
        export DEVYAT_SIGNING_IDENTITY="${distribution[1]}"
        print "Firma: Developer ID Application (${distribution[1][1,8]}…), la de la release"
    elif (( ${#distribution} > 1 )); then
        print -u2 "Aviso: hay ${#distribution} identidades «Developer ID Application»; elige una con DEVYAT_SIGNING_IDENTITY."
    fi
fi

zsh scripts/build-app.sh

running() { [[ -n "$(pgrep -f '(devyat|Stalker)\.app/Contents/MacOS/(devyat|Stalker)( |$)' || true)" ]] }
if running; then
    print "Cerrando devyat (si está grabando, primero guarda la sesión)…"
    # NSRunningApplication.terminate asks the app to quit normally (applicationShouldTerminate).
    for id in "$bundle_id" "$former_id"; do
        osascript -l JavaScript -e "ObjC.import('AppKit'); var apps = \$.NSRunningApplication.runningApplicationsWithBundleIdentifier('$id'); for (var i = 0; i < apps.count; i++) { apps.objectAtIndex(i).terminate; }" >/dev/null
    done
    for _ in {1..120}; do running || break; sleep 0.5; done
    if running; then
        print -u2 "devyat sigue abierto (¿guardando una sesión larga?). Ciérralo y vuelve a correr este script."
        exit 1
    fi
fi

mkdir -p "$target_dir"
rm -rf "$target"
ditto dist/devyat.app "$target"
codesign --verify --strict "$target"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
if [[ -L "$former" ]]; then
    # The link that led from the former name to this app.
    rm "$former"
elif [[ -d "$former" && "$(defaults read "$former/Contents/Info.plist" CFBundleIdentifier 2>/dev/null)" == "$former_id" ]]; then
    # One copy only: the same app under its former name.
    "$lsregister" -u "$former" 2>/dev/null || true
    rm -rf "$former"
fi
"$lsregister" -f "$target"
mdimport "$target" 2>/dev/null || true
# One copy only, so Spotlight/Raycast never offer the stale build in dist/.
"$lsregister" -u dist/devyat.app 2>/dev/null || true
rm -rf dist/devyat.app
print "Instalado: $target ($(defaults read "$target/Contents/Info.plist" CFBundleShortVersionString))"
[[ -n "${DEVYAT_NO_OPEN:-}" ]] || open "$target"
