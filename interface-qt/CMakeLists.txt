# nes2gbc — recompilador semântico de NES para Game Boy Color.
# Copyright (C) 2026 Gabriel Santos
# SPDX-License-Identifier: GPL-3.0-only
#
# Este programa é software livre: você pode redistribuí-lo e/ou
# modificá-lo sob os termos da GNU General Public License, versão 3,
# conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

cmake_minimum_required(VERSION 3.21)

# Fonte unica da versao: [workspace.package] version do Cargo.toml da
# raiz do repositorio. A GUI recebe NES2GBC_VERSAO daqui e usa a mesma
# constante no titulo, nas boas-vindas, na checagem do nucleo, no
# Sobre e no Manual — subir a versao e editar so o Cargo.toml.
# O literal abaixo e reserva para compilar interface-qt fora do
# repositorio (sem o Cargo.toml ao lado); nesse caso ele precisa ser
# mantido igual ao do Cargo.toml na mao.
set(NES2GBC_VERSAO "0.6.0")
set(CARGO_TOML_RAIZ "${CMAKE_CURRENT_SOURCE_DIR}/../Cargo.toml")
if(EXISTS "${CARGO_TOML_RAIZ}")
    file(READ "${CARGO_TOML_RAIZ}" CONTEUDO_CARGO_TOML)
    set(CMAKE_MATCH_1 "")
    string(REGEX MATCH
        "\\[workspace\\.package\\][^[]*version[ \t]*=[ \t]*\"([0-9]+\\.[0-9]+\\.[0-9]+)\""
        _casamento "${CONTEUDO_CARGO_TOML}")
    if(CMAKE_MATCH_1)
        set(NES2GBC_VERSAO "${CMAKE_MATCH_1}")
    else()
        message(WARNING
            "Nao achei [workspace.package] version em ${CARGO_TOML_RAIZ}; "
            "usando a versao reserva ${NES2GBC_VERSAO}.")
    endif()
    # Reconfigurar sozinho quando a versao do Cargo.toml mudar.
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
        "${CARGO_TOML_RAIZ}")
endif()

project(nes2gbc-gui VERSION ${NES2GBC_VERSAO} LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
if(NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE Release)
endif()

find_package(Qt6 REQUIRED COMPONENTS Core Gui Widgets)

add_executable(nes2gbc-gui src/main.cpp)
target_link_libraries(nes2gbc-gui PRIVATE Qt6::Core Qt6::Gui Qt6::Widgets)
target_compile_definitions(nes2gbc-gui PRIVATE
    NES2GBC_VERSAO="${PROJECT_VERSION}")
if(MSVC)
    target_compile_options(nes2gbc-gui PRIVATE /W4 /utf-8)
else()
    target_compile_options(nes2gbc-gui PRIVATE -Wall -Wextra)
endif()
set_target_properties(nes2gbc-gui PROPERTIES
    WIN32_EXECUTABLE ON
    MACOSX_BUNDLE ON
    OUTPUT_NAME "nes2gbc-gui")

# O nucleo Rust (CLI nes2gbc) fica ao lado da GUI: e ele que a interface
# chama para analisar e gerar o .gbc. Os scripts em ferramentas/
# compilam o nucleo antes e montam a dist limpa; aqui so copiamos se ele
# existir. A GUI confere a versao do nucleo ao abrir.
if(WIN32)
    set(NUCLEO_PADRAO "${CMAKE_CURRENT_SOURCE_DIR}/../target/release/nes2gbc.exe")
else()
    set(NUCLEO_PADRAO "${CMAKE_CURRENT_SOURCE_DIR}/../target/release/nes2gbc")
endif()
set(NUCLEO_EXECUTAVEL "${NUCLEO_PADRAO}" CACHE FILEPATH
    "Executavel do nucleo Rust (nes2gbc) para copiar ao lado da GUI")
if(EXISTS "${NUCLEO_EXECUTAVEL}")
    add_custom_command(TARGET nes2gbc-gui POST_BUILD
        COMMAND ${CMAKE_COMMAND} -E copy_if_different
                "${NUCLEO_EXECUTAVEL}" "$<TARGET_FILE_DIR:nes2gbc-gui>/"
        COMMENT "Copiando o nucleo nes2gbc para junto da GUI")
else()
    message(WARNING
        "Nucleo Rust nao encontrado em ${NUCLEO_EXECUTAVEL}. "
        "A GUI compila, mas analisar/gerar so funciona com o nucleo ao lado "
        "dela ou no PATH. Rode o script em ferramentas/ para compilar tudo.")
endif()
