#!/usr/bin/env bash
# Build the user-level Windows installer from the exact published browser executable.
set -euo pipefail
export LC_ALL=C.UTF-8
root=$(cd "$(dirname "$0")/../.." && pwd)
exe=$(realpath -e "$1")
out=$(realpath -e "$2")
build=$SILQO_BETA_BUILD
version=$(sed -n '/^\[package\]$/,/^\[dependencies\]$/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")
[[ $version =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]
major=${BASH_REMATCH[1]}
minor=${BASH_REMATCH[2]}
patch=${BASH_REMATCH[3]}
[[ $build =~ ^[1-9][0-9]{0,4}$ && $build -le 65535 ]]
(( major <= 65535 && minor <= 65535 && patch <= 65535 ))
setup="$out/Silqo-setup-windows-x64.exe"
[[ ! -e $setup && -s $exe && -d $out ]]
makensis -V2 -WX -INPUTCHARSET UTF8 "-DSRC=$root" "-DOUT=$out" "-DPAYLOAD=$exe" \
  "-DBASE=$version" "-DBUILD=$build" "-DVHIGH=$((major * 65536 + minor))" \
  "-DVLOW=$((patch * 65536 + build))" "$root/packaging/windows/setup.nsi"
test -s "$setup"
# Verify the embedded file, including its signature if one was supplied.
7z x -so "$setup" silqo.exe | cmp - "$exe"
echo "Verified Silqo $version-beta.$build installer"
