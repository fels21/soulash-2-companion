#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TOOLCHAIN_DIR="${LLVM_MINGW_DIR:-/tmp/llvm-mingw}"
TARGET="x86_64-pc-windows-gnullvm"
OUTPUT="$ROOT/artifacts/windows-phase0"
APP_OUTPUT="$ROOT/artifacts/windows-app"
APP_ZIP="$ROOT/artifacts/Soulash2Companion-Windows-Portable.zip"

if [[ ! -x "$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang" ]]; then
  echo "Falta LLVM-MinGW en $TOOLCHAIN_DIR." >&2
  echo "Define LLVM_MINGW_DIR o descarga una distribución portable." >&2
  exit 1
fi

rustup target add "$TARGET"

PATH="$TOOLCHAIN_DIR/bin:$PATH" \
CC_x86_64_pc_windows_gnullvm="$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang" \
CXX_x86_64_pc_windows_gnullvm="$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang++" \
AR_x86_64_pc_windows_gnullvm="$TOOLCHAIN_DIR/bin/llvm-ar" \
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang" \
cargo build --release --target "$TARGET" --locked

PATH="$TOOLCHAIN_DIR/bin:$PATH" \
CC_x86_64_pc_windows_gnullvm="$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang" \
CXX_x86_64_pc_windows_gnullvm="$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang++" \
AR_x86_64_pc_windows_gnullvm="$TOOLCHAIN_DIR/bin/llvm-ar" \
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$TOOLCHAIN_DIR/bin/x86_64-w64-mingw32-clang" \
npx tauri build --target "$TARGET" --no-bundle --ci

rm -rf "$OUTPUT"
mkdir -p "$OUTPUT"
cp "$ROOT/target/$TARGET/release/soulash-inspect.exe" "$OUTPUT/"
cp "$TOOLCHAIN_DIR/x86_64-w64-mingw32/bin/libunwind.dll" "$OUTPUT/"
cp "$ROOT/scripts/portable/Run-Inspection.ps1" "$OUTPUT/"
cp "$ROOT/scripts/portable/Run-Inspection.cmd" "$OUTPUT/"

(
  cd "$OUTPUT"
  sha256sum soulash-inspect.exe libunwind.dll > SHA256SUMS.txt
)

echo "Portable generado en: $OUTPUT"

rm -rf "$APP_OUTPUT"
mkdir -p "$APP_OUTPUT"
cp "$ROOT/src-tauri/target/$TARGET/release/soulash-companion-app.exe" "$APP_OUTPUT/Soulash2Companion.exe"
cp "$ROOT/src-tauri/target/$TARGET/release/WebView2Loader.dll" "$APP_OUTPUT/"
cp "$ROOT/target/$TARGET/release/soulash-inspect.exe" "$APP_OUTPUT/"
cp "$TOOLCHAIN_DIR/x86_64-w64-mingw32/bin/libunwind.dll" "$APP_OUTPUT/"
cat > "$APP_OUTPUT/README.txt" <<'EOF'
Soulash 2 Companion - Windows portable test build

1. Copia esta carpeta a Windows.
2. Ejecuta Soulash2Companion.exe.
3. Si Windows pregunta por WebView2, instala Microsoft Edge WebView2 Runtime.
4. En la app, selecciona la carpeta de instalacion de Soulash 2 y la carpeta de save.

Incluye tambien soulash-inspect.exe para diagnostico CLI.
No modifica la instalacion ni los saves de Soulash 2.
EOF

(
  cd "$APP_OUTPUT"
  sha256sum Soulash2Companion.exe soulash-inspect.exe libunwind.dll WebView2Loader.dll > SHA256SUMS.txt
)

python3 - <<PY
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
root = Path(r"$APP_OUTPUT")
out = Path(r"$APP_ZIP")
if out.exists():
  out.unlink()
with ZipFile(out, "w", ZIP_DEFLATED) as archive:
  for path in sorted(root.rglob("*")):
    if path.is_file():
      archive.write(path, Path("windows-app") / path.relative_to(root))
PY

echo "App portable generada en: $APP_OUTPUT"
echo "ZIP generado en: $APP_ZIP"
