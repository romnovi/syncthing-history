#!/bin/sh
# Prints the licences of everything compiled into the binary, except the UI,
# whose licences Vite collects. MIT, Apache-2.0 and others require shipping them.
set -eu
cd "$(dirname "$0")"

echo "syncthing-history includes the following software."
cargo tree --locked --edges normal --prefix none --format '{p}|{l}|{r}' | sed 's/ (\*)$//' | sort -u |
  while IFS='|' read -r package licence repository; do
    name=${package%% *}
    version=${package#* v}
    version=${version%% *}
    [ "$name" = syncthing-history ] && continue
    printf '\n\n======== %s %s (%s)\n%s\n' "$name" "$version" "$licence" "$repository"
    set -- "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$name-$version"
    # With a choice of licences, MIT is the one we use.
    texts=$(find "$1" -maxdepth 1 -type f -iname 'LICENSE-MIT*')
    [ -n "$texts" ] || texts=$(find "$1" -maxdepth 1 -type f \( -iname 'LICEN[SC]E*' -o -iname 'COPYING*' -o -iname 'UNLICENSE*' \))
    [ -n "$texts" ] || echo "(The package contains no licence text.)"
    notices=$(find "$1" -maxdepth 1 -type f \( -iname 'NOTICE*' -o -iname 'COPYRIGHT*' \))
    printf '%s\n%s\n' "$texts" "$notices" | while read -r file; do
      [ -z "$file" ] || { echo; cat "$file"; }
    done
  done

cat <<'TEXT'


======== The Rust standard library (MIT OR Apache-2.0)
https://github.com/rust-lang/rust
Copyright (c) The Rust Project Contributors

======== musl libc (MIT)
https://musl.libc.org
Copyright (c) 2005-2020 Rich Felker, et al.

Both under the MIT licence:

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
TEXT
