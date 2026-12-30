#!/bin/sh
# OMFS Planner (application autonome) sur un Mac à puce Apple, en une ligne de Terminal :
#
#   curl -fsSL https://raw.githubusercontent.com/thomaslgiguere-tech/omfs-planner-app/main/distribution/installer_mac.sh | sh
#
# Relancer la ligne met l'application à jour. Les cas ne sont jamais touchés.
# Téléchargée par curl, macOS ne met pas l'application en quarantaine : pas d'avertissement « développeur non identifié ».
# Variable facultative : OMFS_APPS (dossier où la mettre, défaut /Applications).
set -e

ZIP_URL="https://github.com/thomaslgiguere-tech/omfs-planner-app/releases/latest/download/OMFS-Planner-Mac.zip"
APPS="${OMFS_APPS:-/Applications}"
NAME="OMFS Planner.app"

say()  { printf '\n\033[1m==> %s\033[0m\n' "$1"; }
fail() { printf '\n\033[31mÉCHEC : %s\033[0m\n' "$1" >&2; exit 1; }

say "1/2 Vérification du Mac"
[ "$(uname -s)" = "Darwin" ] || fail "macOS seulement"
[ "$(uname -m)" = "arm64" ] || fail "puce Apple (M1 ou plus récente) nécessaire"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ] || fail "macOS 14 ou plus récent nécessaire (ce Mac : $(sw_vers -productVersion))"
echo "macOS $(sw_vers -productVersion), puce Apple : ok"

say "2/2 OMFS Planner"
[ -w "$APPS" ] || APPS="$HOME/Applications"
mkdir -p "$APPS"
if pgrep -f "$APPS/$NAME/Contents/MacOS/" >/dev/null; then
    fail "OMFS Planner est ouvert : enregistrez, quittez-le, puis relancez la ligne"
fi
if [ -d "$APPS/$NAME" ] && [ "$(defaults read "$APPS/$NAME/Contents/Info.plist" CFBundleIdentifier 2>/dev/null)" != "local.omfsplanner" ]; then
    fail "$APPS/$NAME existe déjà et n'est pas cette application : déplacez-la d'abord"
fi
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
curl -fL --progress-bar -o "$WORK/app.zip" "$ZIP_URL" || fail "téléchargement impossible"
ditto -x -k "$WORK/app.zip" "$WORK/app"
codesign --verify --deep "$WORK/app/$NAME" 2>/dev/null || fail "archive abîmée : relancez la ligne"
rm -rf "$APPS/$NAME"
ditto "$WORK/app/$NAME" "$APPS/$NAME"

say "Terminé"
echo "OMFS Planner $(defaults read "$APPS/$NAME/Contents/Info.plist" CFBundleShortVersionString) est dans $APPS (et dans le Launchpad)."
[ -n "$OMFS_APPS" ] || open "$APPS/$NAME" || true
