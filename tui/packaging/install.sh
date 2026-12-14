#!/bin/sh
set -eu

script_directory=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
install_directory="${BUCKYBALL_INSTALL_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/buckyball}"
bin_directory="${BUCKYBALL_BIN_DIR:-$HOME/.local/bin}"

for file in buckyball buckyball-core LICENSE README.txt; do
    if [ ! -f "$script_directory/$file" ]; then
        echo "The package is incomplete: $file is missing." >&2
        exit 1
    fi
done

mkdir -p "$install_directory" "$bin_directory"
for file in buckyball buckyball-core LICENSE README.txt; do
    cp "$script_directory/$file" "$install_directory/$file"
done
chmod 755 "$install_directory/buckyball" "$install_directory/buckyball-core"

shell_quote() {
    escaped=$(printf '%s' "$1" | sed "s/'/'\\\\''/g")
    printf "'%s'" "$escaped"
}

launcher=$(shell_quote "$install_directory/buckyball")
wrapper="$bin_directory/.buckyball.$$"
printf '#!/bin/sh\nexec %s "$@"\n' "$launcher" > "$wrapper"
chmod 755 "$wrapper"
mv -f "$wrapper" "$bin_directory/buckyball"

echo "Buckyball installed to $install_directory"
case ":${PATH:-}:" in
    *":$bin_directory:"*)
        echo "Run: buckyball"
        ;;
    *)
        echo "Add $bin_directory to PATH, then run: buckyball"
        echo "For this shell: export PATH=\"$bin_directory:\$PATH\""
        ;;
esac
