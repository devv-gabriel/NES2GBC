# nes2gbc

Recompilador estático de NES (CPU 6502) para Game Boy Color (CPU SM83):
lê o ROM `.nes` fornecido pelo próprio usuário, descobre o código,
constrói uma representação intermediária e gera um ROM `.gbc` (MBC5)
com o código traduzido opcode a opcode, runtime e shims de PPU/joypad.

O desenho completo está em [`docs/arquitetura.md`](docs/arquitetura.md).
A interface principal é a **GUI Qt 6**: ROM de NES na entrada, ROM
`.gbc` na saída.

## Estado atual: 0.4.0 (M0–M4 para NROM, multi-banco; alvo: Antarctic Adventure)

A 0.4.0 saiu de uma auditoria completa (tempo, vídeo, CPU/descoberta e
build) depois de tela preta/branca e velocidade estranha num jogo real.
Correções: despachante conhece o espelho de 16 KiB do NROM-128; tabelas
de salto são seguidas e `JMP` indireto com ponteiro constante é
resolvido; apresentação sem escrita em VRAM durante o desenho (janela
preparada em buffer WRAM e transferida por GDMA no VBlank, OAM por DMA
`FF46`, dirty granular — rolagem fina não recopia a janela); BG
desligado mostra a cor de fundo, não branco; NMI é contador (quadros
não coalescem), ligar NMI no VBlank dispara na hora, fronteira de
opcode barata; sprite 0 em escala 144/240 com latch; simulador fiel
(bloqueia VRAM/OAM/paleta por modo, HDMA com tempo, RAM externa com
enable/banco); relatório com veredito explícito de risco; build limpo
com deploy verificado. Sem precisão de ciclos do NES: o ritmo é o do
código traduzido limitado pelos quadros, não o do hardware.

**Funciona hoje**

- Parser iNES e NES 2.0, decodificador dos 151 opcodes oficiais do
  6502 e descoberta estática de código/CFG/cobertura para **mapper 0
  (NROM, PRG de 16 ou 32 KiB)**, com detecção de tabelas de salto.
- **IR (M2)** com flags explícitas, classificação de regiões
  (RAM/PPU/APU/ROM/SRAM), liveness de flags e interpretador de
  referência. ADC, SBC e CMP são testados **exaustivamente**
  (256×256×2 casos cada) contra fórmulas independentes.
- **Backend SM83 (M3)** opcode a opcode: cada instrução 6502 vira uma
  sequência SM83 sobre o estado na memória, com flags atualizadas por
  rotina central (carry do SBC/CMP invertido como manda o 6502,
  overflow, BIT, shifts, pilha emulada, `JMP` indireto com o bug de
  página, truque do RTS via despachante). Layout MBC5 **multi-banco**:
  runtime + despachante no banco 0, código traduzido em quantos bancos
  forem precisos (trampolins entre bancos, cair direto sem salto dentro
  do banco), depois PRG, CHR e a tabela do despachante em bancos
  próprios (5 bytes por instrução). É isso que faz um jogo NROM-128 de
  16 KiB de PRG, como **Antarctic Adventure**, caber: a tradução passa
  de um banco e isso deixou de ser problema. O ROM gerado tem cabeçalho
  GBC válido e checksums.
- **Runtime**: boot em modo duplo, NMI aplicado na fronteira do opcode
  após o VBlank, despachante para saltos indiretos/retornos, mapa de
  memória do NES (RAM espelhada, SRAM, PRG) e armadilha visível para
  código não descoberto (nunca executa lixo em silêncio).
- **Shim de PPU (M4)**: CHR planar → intercalado (duas pattern tables
  nos bancos de VRAM), escrita de CHR RAM, nametables sombreadas com
  espelhamento horizontal/vertical/quatro telas, janela visível com
  rolagem copiada a cada quadro (32×32 tiles) e **split de rolagem**
  no meio do quadro (escrita em `$2000`/`$2005` com LY < 144 muda
  SCX/SCY na hora, relativo à base da cópia — HUD fixo + área rolando),
  atributos por tile, paletas NES →
  RGB555, OAM convertida (40 sprites) com DMA `$4014`, status/VBlank,
  sprite 0 hit aproximado (só com BG e sprites ligados e sprite dentro da tela; sprite escondido em Y=$FF não gera hit falso) e joypad `$4016` completo.
- **Áudio parcial**: canais de pulso 1/2 mapeados de forma aproximada
  para CH1/CH2; registradores APU sombreados.
- **GUI Qt 6**: entrada `.nes` (botão ou arrastar e soltar), saída
  `.gbc` sugerida, Analisar, Gerar ROM .gbc, ROM sintética de teste,
  relatório salvável e estado das etapas. A GUI chama o núcleo Rust
  ao lado dela.
- **Verificação**: simulador SM83 próprio (CPU completa + MBC5 +
  interrupções + LY) e testes de ponta a ponta que geram o `.gbc` de
  programas sintéticos, executam no simulador e conferem RAM, VRAM,
  OAM e contadores de quadro, incluindo código traduzido maior que um
  banco com retorno pelo despachante, split de rolagem, espera do sprite 0 (incluindo sprite escondido sem hit falso) e um **teste
  diferencial** que roda um programa pseudo-aleatório de 900 opcodes no
  interpretador de referência e no código traduzido e exige estado,
  flags e os 2 KiB de RAM idênticos byte a byte. Precisão aqui não é
  negociável. Total atual: **54 testes**.

**Ainda não funciona / limites honestos**

- Só mapper 0. UxROM/MMC1 (M6), MMC3 com IRQ de scanline e demais
  mappers ainda não.
- O Antarctic Adventure em si ainda não foi convertido: falta o ROM
  do usuário para analisar cobertura, saltos indiretos e rodar o
  `.gbc` gerado. O perfil NROM-128 é reconhecido no relatório
  (CRC32 PRG+CHR e aviso de espelhamento divergente do cabeçalho).
- Salto indireto para código não descoberto (sem trace/dica) para na
  armadilha do despachante. Traces, `hints.toml` e interpretador 6502
  de reserva são o M7.
- Sem precisão de ciclos: temporização é por opcode/quadro, não por
  ciclo. Efeitos no meio do quadro e sprite 0 hit exato por scanline
  precisam de ajuste por jogo.
- Sprites 8×16, ênfase/grayscale da máscara e DPCM/triângulo/ruído
  ainda não têm equivalente; som de pulso é aproximado.
- A GUI foi compilada e aberta (offscreen, com captura) no Linux com
  Qt 6.5.3; no Windows ela ainda precisa ser compilada na máquina do
  Gabriel (script pronto, abaixo). O `.gbc` gerado foi executado no
  simulador próprio, ainda não num emulador externo nem em hardware.

## Requisitos

- Rust estável (testado com cargo/rustc 1.100.1 no Linux; no Windows,
  rustup com toolchain MSVC). O núcleo não tem dependências externas:
  `cargo build` não precisa de rede.
- GUI: Qt 6 (Widgets), CMake 3.21+ e C++17. No Linux também
  `libgl1-mesa-dev` e `libxkbcommon-dev` (Debian/Ubuntu). No Windows:
  Qt 6 para MSVC + Visual Studio com ferramentas C++.
- Um ROM `.nes` seu. O projeto não inclui ROM de jogo nenhum; há um
  gerador de ROM sintética para teste.

## Como usar

### GUI Qt 6 (entrada .nes → saída .gbc)

Linux:

```bash
./ferramentas/compilar-tudo.sh                    # Qt do sistema
./ferramentas/compilar-tudo.sh ~/Qt/6.5.3/gcc_64  # Qt fora do sistema
./dist/nes2gbc-gui
```

Windows (PowerShell, na pasta do projeto; ajuste o caminho do Qt):

```powershell
powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.8.0\msvc2022_64
.\dist\nes2gbc-gui.exe
```

O script testa e compila o núcleo, compila a GUI, copia os dois para
`dist\` e, no Windows, roda o `windeployqt`. Qualquer falha para o
script na hora. Na GUI: escolha o `.nes` (ou arraste), confira o
caminho do `.gbc` e clique em **Gerar ROM .gbc**.

### Linha de comando

```bash
cargo test
cargo build --release
./target/release/nes2gbc gerar-rom-teste teste.nes
./target/release/nes2gbc analisar teste.nes --detalhes
./target/release/nes2gbc construir teste.nes teste.gbc
./target/release/nes2gbc explicar teste.nes '$C000'
```

No Windows, troque `./target/release/nes2gbc` por
`.\target\release\nes2gbc.exe`.

## Estrutura

```
nes2gbc/
├─ crates/
│  ├─ ines/       parser iNES/NES 2.0
│  ├─ mos6502/    tabela e decodificador de opcodes oficiais
│  ├─ descobrir/  descoberta de código, CFG, cobertura (NROM)
│  ├─ ir/         IR, flags, regiões, liveness, interpretador
│  ├─ gerar/      backend SM83, runtime, layout MBC5
│  ├─ sm83/       simulador SM83 para verificação
│  └─ cli/        binário nes2gbc
├─ interface-qt/  GUI Qt 6 (entrada .nes, saída .gbc, relatório)
├─ ferramentas/   compilar-tudo.sh / compilar-tudo.ps1
├─ docs/arquitetura.md
└─ runtime/       notas do runtime (emitido pelo crate gerar)
```

## Próximos passos

1. **Layout multi-banco** com trampolins, para jogos NROM grandes.
2. **Mappers com banco** (UxROM, MMC1; depois MMC3/IRQ).
3. **Traces + hints + interpretador de reserva** (M7), para saltos
   indiretos e código na RAM não pararem na armadilha.
4. **Áudio completo** (triângulo, ruído, DPCM) e sprites 8×16.
5. **Difftest** contra emulador de NES e teste do `.gbc` em emulador
   externo/hardware (M8).

## Licença

Ainda não definida pelo Gabriel. Até lá, trate o código como privado.
