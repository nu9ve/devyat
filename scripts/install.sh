#!/bin/zsh
# Build, then install the latest Stalker into ~/Applications so Spotlight/Raycast
# always open the current version. Quits a running copy gracefully first (a
# recording in progress is finished and saved, exactly like "Salir de Stalker").
#   STALKER_INSTALL_DIR=/Applications zsh scripts/install.sh   # another folder
#   STALKER_NO_OPEN=1 zsh scripts/install.sh                   # do not relaunch
set -euo pipefail
cd "${0:A:h:h}"

bundle_id="app.nu9ve.stalker"
target_dir="${STALKER_INSTALL_DIR:-$HOME/Applications}"
target="$target_dir/Stalker.app"

zsh scripts/build-app.sh

running() { [[ -n "$(pgrep -f 'Stalker.app/Contents/MacOS/Stalker' || true)" ]] }
if running; then
    print "Cerrando Stalker (si está grabando, primero guarda la sesión)…"
    # NSRunningApplication.terminate asks the app to quit normally (applicationShouldTerminate).
    osascript -l JavaScript -e "ObjC.import('AppKit'); var apps = \$.NSRunningApplication.runningApplicationsWithBundleIdentifier('$bundle_id'); for (var i = 0; i < apps.count; i++) { apps.objectAtIndex(i).terminate; }" >/dev/null
    for _ in {1..120}; do running || break; sleep 0.5; done
    if running; then
        print -u2 "Stalker sigue abierto (¿guardando una sesión larga?). Ciérralo y vuelve a correr este script."
        exit 1
    fi
fi

mkdir -p "$target_dir"
rm -rf "$target"
ditto dist/Stalker.app "$target"
codesign --verify --strict "$target"
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
"$lsregister" -f "$target"
# One copy only, so Spotlight/Raycast never offer the stale build in dist/.
"$lsregister" -u dist/Stalker.app 2>/dev/null || true
rm -rf dist/Stalker.app
print "Instalado: $target ($(defaults read "$target/Contents/Info.plist" CFBundleShortVersionString))"
[[ -n "${STALKER_NO_OPEN:-}" ]] || open "$target"
