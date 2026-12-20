#!/usr/bin/env bash
# nes2gbc — recompilador semântico de NES para Game Boy Color.
# Copyright (C) 2026 Gabriel Santos
# SPDX-License-Identifier: GPL-3.0-only
#
# Este programa é software livre: você pode redistribuí-lo e/ou
# modificá-lo sob os termos da GNU General Public License, versão 3,
# conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

# Compila o nucleo Rust e a GUI Qt 6, e deixa os dois juntos em dist/.
# Uso: ./ferramentas/compilar-tudo.sh [pasta-do-qt] [args extras do CMake...]
#   pasta-do-qt: prefixo do Qt 6 (ex.: ~/Qt/6.5.3/gcc_64). Sem ela, o
#   CMake procura o Qt instalado no sistema. Args extras vao direto para
#   o CMake (ex.: -DOPENGL_INCLUDE_DIR=... em maquina sem libgl dev).
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "erro: cargo nao encontrado; instale o Rust pelo rustup" >&2; exit 1; }
command -v cmake >/dev/null || { echo "erro: cmake nao encontrado" >&2; exit 1; }

echo "== Testando e compilando o nucleo Rust =="
cargo test --offline
cargo build --release --offline

echo "== Compilando a GUI Qt 6 =="
argumentos_cmake=(-S interface-qt -B build-gui -DCMAKE_BUILD_TYPE=Release)
if [ "${1:-}" != "" ]; then
    argumentos_cmake+=(-DCMAKE_PREFIX_PATH="$1")
    shift
fi
argumentos_cmake+=("$@")
cmake "${argumentos_cmake[@]}"
cmake --build build-gui --config Release

mkdir -p dist
cp -f build-gui/nes2gbc-gui dist/
cp -f target/release/nes2gbc dist/
echo "Pronto: dist/nes2gbc-gui (com o nucleo dist/nes2gbc ao lado)"
echo "Para rodar fora desta maquina, a GUI precisa das bibliotecas do Qt 6"
echo "da mesma versao usada na compilacao (ou de um empacotamento AppImage)."
