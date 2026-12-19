# Compila o nucleo Rust e a GUI Qt 6 no Windows, deixando os dois juntos
# em dist\. Qualquer falha para o script na hora (nada de publicar
# executavel velho achando que deu certo).
#
# Uso, na pasta do projeto:
#   powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.8.0\msvc2022_64
#
# Requisitos: Rust (rustup, toolchain MSVC), CMake, Visual Studio com
# ferramentas C++ e Qt 6 para MSVC (o caminho vai em -QtPrefixo).
param(
    [Parameter(Mandatory = $true)]
    [string]$QtPrefixo
)

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

function Executar {
    param([string]$Descricao, [scriptblock]$Comando)
    Write-Host "== $Descricao =="
    & $Comando
    if ($LASTEXITCODE -ne 0) {
        throw "$Descricao falhou (codigo $LASTEXITCODE)"
    }
}

$cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
if (-not (Test-Path $cargo)) {
    $cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
}
if (-not $cargo) {
    throw "cargo nao encontrado. Instale o Rust pelo rustup (toolchain MSVC) e reabra o PowerShell."
}
if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) {
    throw "cmake nao encontrado no PATH. Instale o CMake ou o Visual Studio com ferramentas C++."
}
if (-not (Test-Path (Join-Path $QtPrefixo "lib\cmake\Qt6\Qt6Config.cmake"))) {
    throw "Qt 6 nao encontrado em $QtPrefixo (esperado lib\cmake\Qt6\Qt6Config.cmake). Confira -QtPrefixo."
}

Executar "Testando o nucleo Rust" { & $cargo test --offline }
Executar "Compilando o nucleo Rust" { & $cargo build --release --offline }
Executar "Configurando a GUI Qt 6" {
    cmake -S interface-qt -B build-gui -DCMAKE_PREFIX_PATH="$QtPrefixo"
}
Executar "Compilando a GUI Qt 6" {
    cmake --build build-gui --config Release
}

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item -Force "build-gui\Release\nes2gbc-gui.exe" "dist\"
Copy-Item -Force "target\release\nes2gbc.exe" "dist\"

# windeployqt copia as DLLs do Qt para junto da GUI, para ela abrir sem
# depender do Qt instalado.
$windeployqt = Join-Path $QtPrefixo "bin\windeployqt.exe"
if (Test-Path $windeployqt) {
    Executar "Copiando DLLs do Qt (windeployqt)" {
        & $windeployqt --release --no-translations "dist\nes2gbc-gui.exe"
    }
} else {
    Write-Warning "windeployqt nao encontrado; a GUI vai precisar das DLLs do Qt no PATH."
}

Write-Host "Pronto: dist\nes2gbc-gui.exe (com o nucleo dist\nes2gbc.exe ao lado)"
