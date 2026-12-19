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
    [string]$QtPrefixo = ""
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
# Qt: se -QtPrefixo nao foi dado ou nao confere, procura a instalacao
# mais nova em C:\Qt\<versao>\msvc*_64.
function QtValido([string]$Prefixo) {
    return $Prefixo -and (Test-Path (Join-Path $Prefixo "lib\cmake\Qt6\Qt6Config.cmake"))
}
if (-not (QtValido $QtPrefixo)) {
    # Prefere MSVC; aceita MinGW (a GUI e so a casca, o nucleo Rust
    # continua compilado com MSVC e os dois so conversam por processo).
    $encontrados = @(Get-ChildItem "C:\Qt\*\msvc*_64" -Directory -ErrorAction SilentlyContinue |
        Where-Object { QtValido $_.FullName } |
        Sort-Object FullName -Descending)
    if (-not $encontrados) {
        $encontrados = @(Get-ChildItem "C:\Qt\*\mingw_64" -Directory -ErrorAction SilentlyContinue |
            Where-Object { QtValido $_.FullName } |
            Sort-Object FullName -Descending)
    }
    if ($encontrados) {
        if ($QtPrefixo) {
            Write-Warning "Qt 6 nao encontrado em $QtPrefixo; usando $($encontrados[0].FullName)"
        }
        $QtPrefixo = $encontrados[0].FullName
    }
}
if (-not (QtValido $QtPrefixo)) {
    throw "Qt 6 nao encontrado (procurei em C:\Qt\*\msvc*_64 e C:\Qt\*\mingw_64). Instale pelo instalador do Qt, ou passe -QtPrefixo com o caminho certo."
}
Write-Host "Qt: $QtPrefixo"

# O cmake nem sempre esta no PATH: o instalador do Qt traz um em
# C:\Qt\Tools\CMake_64 e o Visual Studio traz outro dentro da instalacao.
# Procuramos nos lugares conhecidos antes de desistir.
$cmake = (Get-Command cmake -ErrorAction SilentlyContinue).Source
if (-not $cmake) {
    $candidatos = @(
        (Join-Path $QtPrefixo "..\..\Tools\CMake_64\bin\cmake.exe"),
        "C:\Program Files\CMake\bin\cmake.exe"
    )
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.CMake.Project -property installationPath
        if ($vs) {
            $candidatos += Join-Path $vs "Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
        }
    }
    foreach ($candidato in $candidatos) {
        if (Test-Path $candidato) {
            $cmake = (Resolve-Path $candidato).Path
            break
        }
    }
}
if (-not $cmake) {
    throw "cmake nao encontrado no PATH, no Qt (Tools\CMake_64) nem no Visual Studio. Instale o CMake (cmake.org) ou, no instalador do Qt, marque Qt > Tools > CMake; depois rode de novo."
}
Write-Host "cmake: $cmake"
# O Ninja do Qt, se existir, ajuda o cmake a achar um gerador.
$ninjaDir = Join-Path $QtPrefixo "..\..\Tools\Ninja"
if (Test-Path (Join-Path $ninjaDir "ninja.exe")) {
    $env:PATH = "$((Resolve-Path $ninjaDir).Path);$env:PATH"
}


Executar "Testando o nucleo Rust" { & $cargo test --offline }
Executar "Compilando o nucleo Rust" { & $cargo build --release --offline }
$ehMingw = (Split-Path $QtPrefixo -Leaf) -like "mingw*"
if ($ehMingw) {
    # Compilador MinGW que vem com o Qt, em Tools\mingw*_64\bin.
    $mingwBin = Get-ChildItem (Join-Path $QtPrefixo "..\..\Tools\mingw*_64\bin") -Directory -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $mingwBin) {
        throw "Qt MinGW encontrado, mas o compilador em C:\Qt\Tools\mingw*_64 nao. No instalador do Qt, marque Tools > MinGW."
    }
    $env:PATH = "$($mingwBin.FullName);$env:PATH"
    Write-Host "MinGW: $($mingwBin.FullName)"
    Executar "Configurando a GUI Qt 6 (MinGW + Ninja)" {
        & $cmake -S interface-qt -B build-gui -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$QtPrefixo"
    }
    Executar "Compilando a GUI Qt 6" {
        & $cmake --build build-gui
    }
    $guiGerada = "build-gui\nes2gbc-gui.exe"
} else {
    Executar "Configurando a GUI Qt 6" {
        & $cmake -S interface-qt -B build-gui -DCMAKE_PREFIX_PATH="$QtPrefixo"
    }
    Executar "Compilando a GUI Qt 6" {
        & $cmake --build build-gui --config Release
    }
    $guiGerada = "build-gui\Release\nes2gbc-gui.exe"
}

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item -Force $guiGerada "dist\"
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
