#!/usr/bin/env bash
# Resolve imports recursively, not by copying the SDK. Materialize SONAMEs as
# regular files: Skill installers may not preserve symbolic links.
set -euo pipefail
sdk=$1
runtime=$2
bin="$runtime/bin"
case $(uname -s) in
  Linux) bridge=libforge_occt.so ;;
  Darwin) bridge=libforge_occt.dylib ;;
  *) exit 1 ;;
esac
list=$(mktemp)
trap 'rm -f "$list"' EXIT
queue=("$bridge")
for ((i=0; i<${#queue[@]}; ++i)); do
  name=${queue[i]}
  if grep -Fxq "$name" "$list"; then continue; fi
  printf '%s\n' "$name" >> "$list"
  file="$bin/$name"
  if [[ $name != "$bridge" ]]; then
    cp -L "$sdk/lib/$name" "$file"
    chmod u+w "$file"
  fi
  if [[ $bridge == *.so ]]; then
    dynamic=$(readelf -d "$file")
    grep -Eq '\((RUNPATH|RPATH)\).*\[\$ORIGIN\]' <<< "$dynamic" || { echo "Invalid RPATH in $name" >&2; exit 1; }
    while IFS= read -r dep; do
      case $dep in
        libTK*.so.*) queue+=("$dep") ;;
        libc.so.*|libm.so.*|libstdc++.so.*|libgcc_s.so.*|libpthread.so.*|libdl.so.*|librt.so.*|ld-linux-*.so.*) ;;
        *) echo "Unexpected $name dependency: $dep" >&2; exit 1 ;;
      esac
    done < <(sed -n 's/.*(NEEDED).*\[\(.*\)\].*/\1/p' <<< "$dynamic")
  else
    imports=$(otool -L "$file")
    # First two lines are the path and LC_ID_DYLIB, not imports.
    changes=(-id "@loader_path/$name")
    while IFS= read -r dep; do
      case $dep in
        /System/Library/*|/usr/lib/*) ;;
        */libTK*.dylib|libTK*.dylib)
          base=${dep##*/}
          queue+=("$base")
          if [[ $dep != "@loader_path/$base" ]]; then changes+=(-change "$dep" "@loader_path/$base"); fi ;;
        *) echo "Unexpected $name dependency: $dep" >&2; exit 1 ;;
      esac
    done < <(sed -E '1,2d;s/^[[:space:]]+//;s/ \(compatibility version .*//' <<< "$imports")
    install_name_tool "${changes[@]}" "$file"
    # Verify the rewritten Mach-O load commands rather than relying on dyld
    # finding a copy of the SDK on this build machine.
    imports=$(otool -L "$file")
    while IFS= read -r dep; do
      case $dep in
        /System/Library/*|/usr/lib/*|@loader_path/libTK*.dylib|@loader_path/libforge_occt.dylib) ;;
        *) echo "Non-portable $name dependency: $dep" >&2; exit 1 ;;
      esac
    done < <(sed -E '1d;s/^[[:space:]]+//;s/ \(compatibility version .*//' <<< "$imports")
    codesign --force --sign - "$file"
    codesign --verify --strict "$file"
  fi
done
LC_ALL=C sort "$list" > "$runtime/libraries.txt"
