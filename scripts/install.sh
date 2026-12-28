#!/bin/zsh
# Build, then install the latest devyat into ~/Applications so Spotlight/Raycast
# always open the current version. Quits a running copy gracefully first (a
# recording in progress is finished and saved, exactly like "Salir de devyat").
#   STALKER_INSTALL_DIR=/Applications zsh scripts/install.sh   # another folder
#   STALKER_NO_OPEN=1 zsh scripts/install.sh                   # do not relaunch
set -euo pipefail
cd "${0:A:h:h}"

bundle_id="app.nu9ve.stalker"
target_dir="${STALKER_INSTALL_DIR:-$HOME/Applications}"
target="$target_dir/devyat.app"
# Its file name until 2026-12-28.
old="$target_dir/Stalker.app"

zsh scripts/build-app.sh

running() { [[ -n "$(pgrep -f '(devyat|Stalker)\.app/Contents/MacOS/Stalker' || true)" ]] }
if running; then
    print "Cerrando devyat (si está grabando, primero guarda la sesión)…"
    # NSRunningApplication.terminate asks the app to quit normally (applicationShouldTerminate).
    osascript -l JavaScript -e "ObjC.import('AppKit'); var apps = \$.NSRunningApplication.runningApplicationsWithBundleIdentifier('$bundle_id'); for (var i = 0; i < apps.count; i++) { apps.objectAtIndex(i).terminate; }" >/dev/null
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
if [[ -d "$old" && ! -L "$old" ]] && [[ "$(defaults read "$old/Contents/Info.plist" CFBundleIdentifier 2>/dev/null)" == "$bundle_id" ]]; then
    # The same app under its former name. nüün keeps the path of its stalker-session, so the name stays as a link.
    "$lsregister" -u "$old" 2>/dev/null || true
    rm -rf "$old"
    ln -s devyat.app "$old"
fi
"$lsregister" -f "$target"
# One copy only, so Spotlight/Raycast never offer the stale build in dist/.
"$lsregister" -u dist/devyat.app 2>/dev/null || true
rm -rf dist/devyat.app
print "Instalado: $target ($(defaults read "$target/Contents/Info.plist" CFBundleShortVersionString))"
[[ -n "${STALKER_NO_OPEN:-}" ]] || open "$target"
