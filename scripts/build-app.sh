#!/bin/zsh
set -euo pipefail

cd "${0:A:h:h}"
configuration="${CONFIGURATION:-release}"
if [[ "$configuration" != "debug" && "$configuration" != "release" ]]; then
    print -u2 "CONFIGURATION must be debug or release"
    exit 2
fi
swift build --package-path apps/mac -c "$configuration"
binary_directory="$(swift build --package-path apps/mac -c "$configuration" --show-bin-path)"
app_directory="$PWD/dist/devyat.app"
rm -rf "$app_directory"; mkdir -p "$app_directory/Contents/MacOS"
cp "$binary_directory/devyat" "$app_directory/Contents/MacOS/devyat"
# Stable producer endpoint for nüün; never configure a transient .build binary.
cp "$binary_directory/devyat-session" "$app_directory/Contents/MacOS/devyat-session"
# The suite agent (nu9ve-agent-v1), from the pinned core with agent/Cargo.lock and the core's compiler. devyat
# runs `nu9ve agent install --by devyat --auto` and `agent state` at launch and, when the person says «Activar» or
# «Actualizar», `agent install --by devyat`; never `serve` (AgentOffering.swift, SuiteAgent.swift).
agent_toolchain="$HOME/.rustup/toolchains/$(awk -F'"' '/^channel/ {print $2}' agent/rust-toolchain.toml)-$(uname -m | sed 's/arm64/aarch64/')-apple-darwin/bin"
if [[ ! -x "$agent_toolchain/cargo" ]]; then
    print -u2 "Falta el compilador de Rust del core ($agent_toolchain): rustup toolchain install $(awk -F'"' '/^channel/ {print $2}' agent/rust-toolchain.toml)"
    exit 2
fi
PATH="$agent_toolchain:$PATH" cargo build --release --offline --locked --manifest-path agent/Cargo.toml -p nu9ve-mcp --bin nu9ve
cp agent/target/release/nu9ve "$app_directory/Contents/MacOS/nu9ve"
chmod 755 "$app_directory/Contents/MacOS/nu9ve"
"$app_directory/Contents/MacOS/nu9ve" --version >/dev/null
cp apps/mac/packaging/Info.plist "$app_directory/Contents/Info.plist"
# nu9ve-icon-v1: the icons are generated from the pinned core into build/icons (outside git), never kept.
# The bundle carries ScreenBender; the original (the core calls the set `stalker`) is a resource for Apariencia → Ícono, and the
# menu bar uses the Bender template (AppIconSwitcher and StatusItemController).
python3 -I vendor/nu9ve-core/brand/scripts/make-icons.py stalker --out build/icons
icons="build/icons/stalker"
resources="$app_directory/Contents/Resources"
rm -rf "$resources"; mkdir -p "$resources"
cp "$icons/bender/AppIcon.icns" "$resources/AppIcon.icns"
cp "$icons/original/AppIcon.icns" "$resources/AppIconOriginal.icns"
cp "$icons/bender/template-18.png" "$resources/MenuBarTemplate.png"
cp "$icons/bender/template-36.png" "$resources/MenuBarTemplate@2x.png"
# The case that installs the app from its disk image (apps/mac/Sources/Devyat/Installer): the art and the music of the
# Windows Setup, one folder per style.
for style in original devyat; do
    mkdir -p "$resources/Installer/$style"
    cp apps/windows/Devyat.Setup/Assets/$style/{asa,broches,abiertos,caja,nombre}{.jpg,-alfa.png} \
        apps/windows/Devyat.Setup/Assets/$style/{calma,lleno,efectos}.m4a "$resources/Installer/$style/"
done
# The licenses of the crates inside the agent: MIT, BSD and ISC ask for them in every copy. «Acerca de» opens the file.
PATH="$agent_toolchain:$PATH" python3 -I vendor/nu9ve-core/scripts/nu9ve_notices.py "$resources/ThirdParty.txt" \
    --app devyat --workspace agent/Cargo.toml --target "$(uname -m | sed 's/arm64/aarch64/')-apple-darwin"
# Which source this build came from, for "Acerca de" (AppIdentity: Nu9veBuildID/Nu9veBuildDate).
build_id="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
if [[ -n "$(git status --porcelain 2>/dev/null)" ]]; then
    build_id+="+dirty.$(git diff HEAD 2>/dev/null | shasum | cut -c1-6)"
fi
plutil -insert Nu9veBuildID -string "$build_id" "$app_directory/Contents/Info.plist"
plutil -insert Nu9veBuildDate -string "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$app_directory/Contents/Info.plist"
plutil -lint "$app_directory/Contents/Info.plist"
# A stable identity keeps macOS privacy permissions across rebuilds. Ad hoc ("-")
# changes the signature every build, so macOS treats each build as a new app.
# Order, as nüün (`install_media_app.py`): DEVYAT_SIGNING_IDENTITY, NU9VE_SIGN_IDENTITY, the only
# valid «Apple Development» identity in the keychain (by SHA-1, so no name reaches the log), the
# self-signed of create-dev-certificate.sh (its name was «Stalker Local Development»), then ad hoc. DEVYAT_AD_HOC=1 forces ad hoc.
identity="${DEVYAT_SIGNING_IDENTITY:-${NU9VE_SIGN_IDENTITY:-}}"
if [[ "${DEVYAT_AD_HOC:-}" == "1" ]]; then
    identity="-"
fi
if [[ -z "$identity" ]]; then
    development=("${(@f)$(security find-identity -v -p codesigning 2>/dev/null | awk '/"Apple Development:/ {print $2}')}")
    development=(${development:#})
    if (( ${#development} == 1 )); then
        identity="${development[1]}"
        print "Firma: Apple Development (${identity[1,8]}…)"
    elif (( ${#development} > 1 )); then
        print -u2 "Aviso: hay ${#development} identidades «Apple Development»; elige una con NU9VE_SIGN_IDENTITY."
    fi
fi
for name in "devyat Local Development" "Stalker Local Development"; do
    if [[ -z "$identity" ]] && security find-certificate -c "$name" >/dev/null 2>&1; then identity="$name"; fi
done
if [[ -z "$identity" ]]; then
    identity="-"
    print -u2 "Aviso: firma ad hoc. macOS volverá a pedir permisos tras cada build."
fi
# Inside out with the core's helper: the engine, the agent, then the app. The agent (xyz.nu9ve.agent) keeps the
# device key in the keychain, which trusts code by its designated requirement: by team, so the agent nüün installed
# and the one devyat carries are the same code to it (practices §2.1). Ad hoc has no team and keeps the default.
sign_identity=(--identity "$identity")
[[ "$identity" == "-" ]] && sign_identity=(--ad-hoc)
python3 -I vendor/nu9ve-core/scripts/nu9ve_sign.py sign "$app_directory" "${sign_identity[@]}" \
    --inner Contents/MacOS/devyat-session --inner Contents/MacOS/nu9ve \
    --team-requirement Contents/MacOS/nu9ve --entitlements apps/mac/packaging/Devyat.entitlements >/dev/null
print "Built: $app_directory"
