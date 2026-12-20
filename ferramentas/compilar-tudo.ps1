# nes2gbc — recompilador semântico de NES para Game Boy Color.
# Copyright (C) 2026 Gabriel Santos
# SPDX-License-Identifier: GPL-3.0-only
#
# Este programa é software livre: você pode redistribuí-lo e/ou
# modificá-lo sob os termos da GNU General Public License, versão 3,
# conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

# Compila o nucleo Rust e a GUI Qt 6 no Windows, deixando os dois juntos
# em dist\. Qualquer falha para o script na hora: nada de publicar
# executavel velho ou misturado achando que deu certo.
#
# Uso, na pasta do projeto:
#   powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1
#   powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64
#
# -QtPrefixo e opcional: sem ele, o script procura o Qt mais novo em
# C:\Qt, D:\Qt e %USERPROFILE%\Qt, preferindo msvc2022_64 exato e
# aceitando mingw_64 (a GUI e so a casca; o nucleo Rust continua MSVC).
# Requisitos: Rust com host MSVC (rustup), Qt 6 (MSVC ou MinGW) e, para
# a variante MSVC, Visual Studio com ferramentas C++. CMake e Ninja sao
# procurados no Qt (Tools) e no Visual Studio antes do PATH.
param(
    [string]$QtPrefixo = ""
)

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$raizProjeto = (Get-Location).Path

function Executar {
    param([string]$Descricao, [scriptblock]$Comando)
    Write-Host "== $Descricao =="
    & $Comando
    if ($LASTEXITCODE -ne 0) {
        throw "$Descricao falhou (codigo $LASTEXITCODE)"
    }
}

# --- Rust: precisa ser host MSVC, nao GNU/MinGW ---
$cargo = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
if (-not (Test-Path $cargo)) {
    $cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
}
if (-not $cargo) {
    throw "cargo nao encontrado. Instale o Rust pelo rustup (toolchain MSVC) e reabra o PowerShell."
}
$rustc = Join-Path (Split-Path $cargo) "rustc.exe"
if (-not (Test-Path $rustc)) {
    $rustc = (Get-Command rustc -ErrorAction SilentlyContinue).Source
}
if (-not $rustc) {
    throw "rustc nao encontrado ao lado do cargo. Reinstale o Rust pelo rustup."
}
$infoRustc = & $rustc -vV
$linhaHost = $infoRustc | Where-Object { $_ -like "host:*" } | Select-Object -First 1
if (-not $linhaHost -or $linhaHost -notmatch "msvc") {
    throw "rustc com host nao-MSVC ($linhaHost). O nucleo precisa do host MSVC: rustup default stable-x86_64-pc-windows-msvc"
}
Write-Host "rustc: $linhaHost"

# --- Qt: deteccao por versao numerica, msvc2022_64 exato primeiro ---
function QtValido([string]$Prefixo) {
    return $Prefixo -and (Test-Path (Join-Path $Prefixo "lib\cmake\Qt6\Qt6Config.cmake"))
}
function VersaoDoQt([string]$Caminho) {
    $parte = Split-Path (Split-Path $Caminho -Parent) -Leaf
    $versao = $null
    if ([version]::TryParse($parte, [ref]$versao)) { return $versao }
    return [version]"0.0"
}
if (-not (QtValido $QtPrefixo)) {
    # So raizes cuja unidade existe: Join-Path numa unidade ausente
    # (ex.: D: sem disco) lanca DriveNotFound em vez de retornar falso.
    $raizesQt = @("C:\Qt", "D:\Qt", (Join-Path $env:USERPROFILE "Qt")) |
        Where-Object { Test-Path $_ }
    $padroes = @("msvc2022_64", "mingw_64")
    $encontrados = @()
    foreach ($padrao in $padroes) {
        foreach ($raiz in $raizesQt) {
            $encontrados += @(Get-ChildItem (Join-Path $raiz "*\$padrao") -Directory -ErrorAction SilentlyContinue |
                Where-Object { QtValido $_.FullName })
        }
        if ($encontrados) { break }
    }
    $encontrados = @($encontrados | Sort-Object { VersaoDoQt $_.FullName } -Descending)
    if ($encontrados) {
        if ($QtPrefixo) {
            Write-Warning "Qt 6 nao encontrado em $QtPrefixo; usando $($encontrados[0].FullName)"
        }
        $QtPrefixo = $encontrados[0].FullName
    }
}
if (-not (QtValido $QtPrefixo)) {
    throw "Qt 6 nao encontrado (procurei msvc2022_64 e mingw_64 em C:\Qt, D:\Qt e %USERPROFILE%\Qt). Instale pelo instalador do Qt ou passe -QtPrefixo com o caminho certo."
}
$ehMingw = (Split-Path $QtPrefixo -Leaf) -like "mingw*"
$variante = if ($ehMingw) { "mingw" } else { "msvc" }
Write-Host "Qt: $QtPrefixo (variante $variante)"

# --- CMake: Qt/Visual Studio antes de um cmake velho do PATH ---
$candidatosCmake = @(
    (Join-Path $QtPrefixo "..\..\Tools\CMake_64\bin\cmake.exe"),
    "C:\Program Files\CMake\bin\cmake.exe"
)
$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.CMake.Project -property installationPath
    if ($vs) {
        $candidatosCmake += Join-Path $vs "Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
    }
}
$cmake = $null
foreach ($candidato in $candidatosCmake) {
    if (Test-Path $candidato) { $cmake = (Resolve-Path $candidato).Path; break }
}
if (-not $cmake) {
    $cmake = (Get-Command cmake -ErrorAction SilentlyContinue).Source
}
if (-not $cmake) {
    throw "cmake nao encontrado no Qt (Tools\CMake_64), no Visual Studio nem no PATH. Instale o CMake ou, no instalador do Qt, marque Qt > Tools > CMake."
}
Write-Host "cmake: $cmake"
& $cmake --version | Select-Object -First 1 | Write-Host

# Ninja do Qt no PATH (obrigatorio na variante MinGW).
$ninjaDir = Join-Path $QtPrefixo "..\..\Tools\Ninja"
$ninjaExe = Join-Path $ninjaDir "ninja.exe"
if (Test-Path $ninjaExe) {
    $env:PATH = "$((Resolve-Path $ninjaDir).Path);$env:PATH"
}
if ($ehMingw -and -not (Get-Command ninja -ErrorAction SilentlyContinue)) {
    throw "ninja nao encontrado (esperado em C:\Qt\Tools\Ninja ou no PATH). No instalador do Qt, marque Tools > Ninja."
}

Executar "Testando o nucleo Rust" { & $cargo test --offline }
Executar "Compilando o nucleo Rust" { & $cargo build --release --offline }

# Build da GUI separado por variante: cache de MinGW nunca mistura com
# MSVC, nem Qt velho com Qt novo.
$buildGui = "build-gui-$variante"
$cacheCmake = Join-Path $buildGui "CMakeCache.txt"
if (Test-Path $cacheCmake) {
    $cache = Get-Content $cacheCmake -Raw
    $qtNoCache = [regex]::Escape(($QtPrefixo -replace "\\", "/"))
    if ($cache -notmatch $qtNoCache) {
        Write-Warning "Cache de $buildGui era de outro Qt; apagando para reconfigurar limpo."
        Remove-Item -Recurse -Force $buildGui
    }
}

$mingwBin = $null
if ($ehMingw) {
    $mingwBin = Get-ChildItem (Join-Path $QtPrefixo "..\..\Tools\mingw*_64\bin") -Directory -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $mingwBin) {
        throw "Qt MinGW encontrado, mas o compilador em Tools\mingw*_64 nao. No instalador do Qt, marque Tools > MinGW."
    }
    $env:PATH = "$($mingwBin.FullName);$env:PATH"
    Write-Host "MinGW: $($mingwBin.FullName)"
    & (Join-Path $mingwBin.FullName "g++.exe") --version | Select-Object -First 1 | Write-Host
    Executar "Configurando a GUI Qt 6 (MinGW + Ninja)" {
        & $cmake -S interface-qt -B $buildGui -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$QtPrefixo"
    }
    Executar "Compilando a GUI Qt 6" { & $cmake --build $buildGui }
    $guiGerada = "$buildGui\nes2gbc-gui.exe"
} else {
    Executar "Configurando a GUI Qt 6 (MSVC)" {
        & $cmake -S interface-qt -B $buildGui -DCMAKE_PREFIX_PATH="$QtPrefixo"
    }
    Executar "Compilando a GUI Qt 6" { & $cmake --build $buildGui --config Release }
    $guiGerada = "$buildGui\Release\nes2gbc-gui.exe"
}
if (-not (Test-Path $guiGerada)) {
    throw "GUI nao foi gerada em $guiGerada"
}
if (-not (Test-Path "target\release\nes2gbc.exe")) {
    throw "nucleo nao foi gerado em target\release\nes2gbc.exe"
}

# dist limpa: DLL de Qt velho misturada com GUI nova e tela estranha.
$dist = Join-Path $raizProjeto "dist"
if (Test-Path $dist) {
    $distResolvida = (Resolve-Path $dist).Path
    if ($distResolvida -ne $dist -or $distResolvida -eq $raizProjeto) {
        throw "caminho de dist inesperado ($distResolvida); nao apago por seguranca."
    }
    # GUI aberta trava as DLLs da dist; avisa em vez de erro cru.
    $guiAberta = Get-Process nes2gbc-gui -ErrorAction SilentlyContinue
    if ($guiAberta) {
        throw "A GUI nes2gbc-gui esta aberta e trava as DLLs da dist. Feche a janela da GUI e rode o script de novo."
    }
    try {
        Remove-Item -Recurse -Force $dist -ErrorAction Stop
    } catch {
        throw "Nao consegui apagar a dist ($($_.Exception.Message)). Feche a GUI e qualquer programa usando arquivos dela e rode de novo."
    }
}
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item -Force $guiGerada "dist\"
Copy-Item -Force "target\release\nes2gbc.exe" "dist\"

$windeployqt = Join-Path $QtPrefixo "bin\windeployqt.exe"
if (-not (Test-Path $windeployqt)) {
    throw "windeployqt nao encontrado em $windeployqt; sem ele a GUI nao abre fora desta maquina."
}
Executar "Copiando DLLs do Qt (windeployqt)" {
    & $windeployqt --release --no-translations "dist\nes2gbc-gui.exe"
}

# Runtime MinGW: windeployqt nem sempre copia; copiamos e exigimos.
if ($ehMingw) {
    foreach ($dll in @("libgcc_s_seh-1.dll", "libstdc++-6.dll", "libwinpthread-1.dll")) {
        $origem = Join-Path $mingwBin.FullName $dll
        if (-not (Test-Path $origem)) {
            throw "DLL do runtime MinGW nao encontrada: $origem"
        }
        Copy-Item -Force $origem "dist\"
    }
}

# Verificacao final: faltou DLL, o script falha aqui, nao na mao do usuario.
$obrigatorios = @(
    "dist\nes2gbc-gui.exe",
    "dist\nes2gbc.exe",
    "dist\platforms\qwindows.dll",
    "dist\Qt6Core.dll",
    "dist\Qt6Gui.dll",
    "dist\Qt6Widgets.dll"
)
if ($ehMingw) {
    $obrigatorios += @("dist\libgcc_s_seh-1.dll", "dist\libstdc++-6.dll", "dist\libwinpthread-1.dll")
}
$faltando = @($obrigatorios | Where-Object { -not (Test-Path $_) })
if ($faltando) {
    throw "deploy incompleto, faltando: $($faltando -join ', ')"
}

Write-Host "Pronto: dist\nes2gbc-gui.exe (com o nucleo dist\nes2gbc.exe ao lado, deploy verificado)"
