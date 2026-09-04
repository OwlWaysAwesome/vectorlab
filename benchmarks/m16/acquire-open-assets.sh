#!/bin/sh
set -eu

open_iconic_dir=${1:-/private/tmp/vectorlab-m16-open-iconic}
output_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/sources/b
mkdir -p "$output_dir"

for scale in 2x 3x 4x 6x 8x; do
  find "$open_iconic_dir/png" -type f -name "*-${scale}.png" | sort | head -n 8 | while IFS= read -r source; do
    cp "$source" "$output_dir/open-iconic-$(basename "$source")"
  done
done

for code in 1f600 1f603 1f604 1f60a 1f642 1f680 1f4a1 1f4bb 1f3af 1f512 1f50d 1f4e6 1f389 1f3a8 1f6b2; do
  curl -fsSL "https://raw.githubusercontent.com/jdecked/twemoji/main/assets/72x72/${code}.png" -o "$output_dir/twemoji-${code}.png"
done

for code in 1F680 1F3AF 1F4A1 1F4BB 1F512 1F50D 1F4E6 1F389 1F3A8 1F6B2 1F3B5 1F30D 1F984 1F98B 1F916; do
  curl -fsSL "https://raw.githubusercontent.com/hfg-gmuend/openmoji/master/color/618x618/${code}.png" -o "$output_dir/openmoji-${code}.png"
done

find "$output_dir" -type f -name '*.png' -print0 | sort -z | xargs -0 shasum -a 256 > "$(dirname "$output_dir")/SOURCE-HASHES.sha256"
