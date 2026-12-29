#!/bin/sh
# Installs Inkleaf for the current user, into ~/.local.
#   ./install.sh               from a release, or after `cargo build --release`
#   ./install.sh --uninstall   removes it again, but keeps your settings
set -eu
here=$(cd "$(dirname "$0")" && pwd)
id=io.github.shuvam_banerji_seal.Inkleaf
prefix=$HOME/.local

# Some menus read these caches instead of the files.
refresh() {
  if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$prefix/share/applications" || true; fi
  if [ -e "$prefix/share/icons/hicolor/icon-theme.cache" ]; then gtk-update-icon-cache -q -t -f "$prefix/share/icons/hicolor" || true; fi
}

case ${1-} in
  "") ;;
  --uninstall)
    rm -f "$prefix/bin/inkleaf" "$prefix/share/applications/$id.desktop" "$prefix/share/icons/hicolor/scalable/apps/$id.svg" \
      "$prefix/share/metainfo/$id.metainfo.xml"
    refresh
    echo "Removed. Your settings are still in ~/.config/inkleaf."
    exit;;
  *) sed -n '2,4s/^# \{0,1\}//p' "$0"; exit 2;;
esac

bin=$here/bin/inkleaf
[ -x "$bin" ] || bin=$here/target/release/inkleaf
[ -x "$bin" ] || { echo "Build it first: cargo build --release" >&2; exit 1; }
# Without a choice of yours, the newest PDF app would become the default.
default=$(xdg-mime query default application/pdf 2>/dev/null || true)
tmp=$(mktemp); trap 'rm -f "$tmp"' EXIT
sed "s|^Exec=[^ ]*|Exec=$prefix/bin/inkleaf|" "$here/data/$id.desktop" > "$tmp"
install -Dm755 -t "$prefix/bin" "$bin"
install -Dm644 "$tmp" "$prefix/share/applications/$id.desktop"
install -Dm644 -t "$prefix/share/icons/hicolor/scalable/apps" "$here/data/$id.svg"
install -Dm644 -t "$prefix/share/metainfo" "$here/data/$id.metainfo.xml"
refresh
if [ "$default" ] && [ "$(xdg-mime query default application/pdf)" != "$default" ]; then
  mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}"
  xdg-mime default "$default" application/pdf
fi
echo "Done. Open Inkleaf from your app menu."
