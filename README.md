# nes2gbc

Recompilador estático de NES para Game Boy Color: lê o ROM `.nes`
fornecido pelo próprio usuário e gera um ROM `.gbc` (MBC5, somente
GBC) com código SM83 nativo — um **port** do jogo, não um emulador
rodando dentro do GBC.

A interface principal é a **GUI Qt 6** (`.nes` na entrada, `.gbc` na
saída); a CLI faz o mesmo pelo terminal. O núcleo é Rust puro, sem
dependências externas, com nomes e comentários em pt-BR. O projeto
não inclui ROM de jogo nenhum.

## A ideia: máquina semântica

A arquitetura atual (19/12/2026), depois de a
tradução opcode a opcode (versões 0.1–0.5.5) se mostrar o caminho
errado — gráficos remendados, som dessincronizado, fluidez estranha:

> Criar uma máquina semântica de NES (uma espécie de emulador bem
> fiel) e uma máquina semântica de GBC (muito fiel ao hardware).
> As máquinas rodam num PC, conversam entre si, mas é uma coisa só:
> geram o intermediário e depois geram outra ROM GBC.

```
ROM .nes ──► máquina semântica do NES (oráculo fiel, no PC)
                    │  significado: blocos, efeitos de vídeo/som/controle
                    ▼
             intermediário semântico (IR)
                    ▲  custo e capacidade, em ciclos T
                    │
             máquina semântica do GBC (alvo fiel, no PC)
                    │
                    ▼
             ROM .gbc nativa (SM83, MBC5, velocidade dupla)
```

- A **máquina do NES** executa o jogo fielmente no PC, sem limite de
  tempo real (~691 quadros/s no jogo de referência), produz a verdade
  de referência quadro a quadro e eleva o código para a IR.
- O **intermediário** representa significado, não forma: blocos com
  sucessores tipados e efeitos classificados (`EscreverVRAM`,
  `TransferirOAM`, `EscritaAPU`, `LerJoypad`…), com orçamento de
  tempo por quadro.
- A **máquina do GBC** responde quanto cada efeito custa no hardware
  alvo e o que cabe (BG/Window, 40 sprites, HDMA, paletas, canais de
  som); onde não cabe, a IR é reescrita antes de gerar código.
- O **rebaixador** transforma a IR em SM83 nativo, com alocação de
  registradores por bloco e rotinas geradas específicas por efeito —
  sem shim genérico interpretando registrador de PPU em tempo de
  execução no caminho principal.
- **Verificação diferencial** contínua: oráculo × IR interpretada ×
  ROM no emulador externo × hardware real.

Por que não um emulador dentro do GBC? Foi medido: um interpretador
6502 em SM83 bem otimizado entrega **15,5% da CPU do NES** (faltam
6,4×) só no núcleo, sem vídeo nem som. O orçamento é de ~4,69 ciclos
T do GBC por ciclo do NES. Detalhes em
[`docs/desempenho.md`](docs/desempenho.md).

## Estado atual medido

Jogo de referência: **Antarctic Adventure** (mapper 0/NROM, PRG de
16 KiB, CHR de 8 KiB). Estado: **etapa 6** da
máquina semântica (correção a partir do vídeo em hardware real),
aguardando reteste no aparelho. Não é 100% nem 60/s — os números:

| Medição | Valor | Método |
|---|---|---|
| Título | ~56 quadros de lógica/s | PyBoy modo CGB, janela após estabilizar |
| Partida | **49,4 quadros de lógica/s** | PyBoy CGB, 600 quadros de lógica desde o Start (carga fixa) |
| Som | ~99% do andamento original | tick desacoplado da lógica; loop de 25,7 s igual no hardware |
| Suíte | 109/109 testes | `cargo test --workspace` |
| Soak | 36.000 quadros GBC sem congelar | PyBoy CGB, ~10 min emulados |
| Cobertura da IR | 4.180 instruções em 1.401 blocos; 100% do executado no roteiro de 1.800 quadros | oráculo + trace |
| Diferencial IR × oráculo | 1.800 quadros, 0 divergências | quadro a quadro, roteiro com partida |

Evolução da partida na mesma carga fixa: 32,3/s (0.5.5, opcode a
opcode) → 44,9 (etapa 3) → 47,5 (etapa 4) → 48,4 (etapa 5
integrada) → 49,4 (etapa 6). A meta continua sendo os 60,1/s do NES;
hoje ~27% das telas repetem o quadro anterior, o que se sente como
fluidez irregular.

### Hardware real

Testado por Gabriel num **Game Boy Color kiwi (CGB-001)** com
flashcart **GB Pro+ REV.H** (microSD, MBC5), com vídeo gravado do
aparelho (etapa 5): a ROM grava na flash do cartucho, boota, título
abre, menu navega, mapa sem barra preta, partida contínua por ~90 s
sem congelar, música no andamento certo. O vídeo também provou dois
defeitos que o emulador não mostrava — HUD da partida ausente
("sem marcar pontos") e título/menu degradados — corrigidos na
etapa 6 e **aguardando reteste no hardware** para fechar. SameBoy
ainda não foi testado.

## Escopo honesto

- **Hoje: mapper 0 (NROM)** — PRG de 16 ou 32 KiB, CHR ROM ou RAM.
  É o território dos jogos simples da primeira geração do NES.
- **Caminho declarado**: mappers com troca de banco (UxROM, MMC1 e
  depois MMC3 com IRQ de varredura) são etapas futuras — a máquina
  do NES aprende o mapper, a do GBC responde com o MBC5. Nenhum
  deles funciona hoje; não acredite em lista maior que esta.
- Cada jogo sai com **cobertura declarada em número** (instruções
  elevadas, saltos indiretos resolvidos por trace, o que ficou de
  fora). Descoberta de código é indecidível no geral: "qualquer ROM
  perfeito" não é uma promessa deste projeto.
- A geometria 256×240 → 160×144 perde informação por definição.
  Corte, compressão de faixa e HUD em camada Window são políticas
  com perdas declaradas — ver
  [`docs/apresentacao-grafica.md`](docs/apresentacao-grafica.md).

## Como compilar

### Windows

Feche a GUI antes de recompilar — executável aberto trava a pasta
`dist\` e a cópia falha. Na pasta do projeto, PowerShell comum:

```powershell
powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64
.\dist\nes2gbc-gui.exe
```

O script procura cargo/rustc (host MSVC, via rustup), Qt, CMake e
Ninja (no Qt e no Visual Studio antes do PATH), testa e compila o
núcleo, compila a GUI, copia os dois para `dist\` e para na hora em
qualquer falha — nunca publica executável velho achando que deu
certo. Sem `-QtPrefixo`, ele procura o Qt mais novo em `C:\Qt`
(aceita `msvc2022_64` e `mingw_64`). Requisitos: Rust estável com
host MSVC, Qt 6 (Widgets), CMake 3.21+, C++17.

### Linux

```bash
./ferramentas/compilar-tudo.sh                    # Qt do sistema
./ferramentas/compilar-tudo.sh ~/Qt/6.5.3/gcc_64  # Qt fora do sistema
./dist/nes2gbc-gui
```

Requisitos: Rust estável, Qt 6 (Widgets), CMake 3.21+, C++17; no
Debian/Ubuntu também `libgl1-mesa-dev` e `libxkbcommon-dev`. O núcleo
Rust não tem dependências externas: `cargo build` não precisa de
rede.

## Como usar

### GUI Qt 6

Escolha o `.nes` (botão ou arrastar e soltar), confira onde o `.gbc`
vai sair e clique em **Gerar ROM .gbc**. **Analisar** mostra o
relatório de descoberta e cobertura antes de gerar; há também ROM
sintética de teste e relatório salvável. A GUI chama o núcleo Rust
que fica ao lado dela em `dist\`.

### Linha de comando

```bash
cargo test
cargo build --release
./target/release/nes2gbc analisar jogo.nes --detalhes
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica
./target/release/nes2gbc explicar jogo.nes '$C000'
./target/release/nes2gbc gerar-rom-teste teste.nes
```

- `analisar` — parser iNES/NES 2.0, descoberta de código, cobertura
  e veredito de risco (saltos indiretos não resolvidos aparecem).
- `construir --semantica` — o caminho atual: oráculo executa o
  roteiro, eleva para a IR e rebaixa para SM83 nativo.
  Sem `--semantica`, usa o tradutor opcode a opcode antigo (0.5.5),
  mantido para comparação. `--sobrescrever` permite substituir a
  saída existente.
- `explicar` — o que um endereço é (código, dado, tabela) e como
  entra na conversão.
- `gerar-rom-teste` — ROM sintética para exercitar a ferramenta sem
  ROM de jogo.

No Windows, troque `./target/release/nes2gbc` por
`.\target\release\nes2gbc.exe`.

### Testar no flashcart (GB Pro+ REV.H)

1. Gere a ROM com nome curto e simples, ex.: `ANTARCTIC.GBC`
   (512 KiB, MBC5+RAM, somente GBC, checksums conferidos).
2. Copie para a **raiz do microSD** (FAT32). Não atualize o firmware
   do GB Pro+ — nesse modelo ele é congelado de fábrica e tentar
   atualizar pode matar o cartucho.
3. Ligue o GBC, selecione a ROM no menu; a primeira gravação na
   flash leva ~14–22 s.
4. Confira: título completo (logo, © KONAMI, menu), partida com HUD
   e placar marcando, som contínuo, fluidez. Se congelar, anote o
   momento/cena — vídeo do título e de ~1 min de partida é a melhor
   evidência para corrigir.

## Limites declarados

- Só mapper 0; sem MMC1/MMC3/UxROM hoje.
- Partida a ~49/s contra 60,1/s do NES: telas repetidas e fluidez
  irregular; sem precisão de ciclos do NES (temporização por
  quadro/efeito, sprite 0 aproximado).
- Compressão da faixa de HUD/logo (28→20 colunas) deforma texto —
  logo sem espaço entre as palavras, REST/SPEED apertados.
- Sprites 64 (NES) → 40 (GBC), 10 por linha; corte lateral/vertical
  da cena é política em aberto.
- Som: envelope/length aproximados, sem DMC e sem sweep (o jogo de
  referência não usa; outros jogos podem precisar).
- HUD/título da etapa 6 corrigidos no emulador, **não provados ainda
  no hardware**; SameBoy não testado; GUI da etapa 6 não compilada
  no Windows nesta rodada.
- Salto indireto para código não descoberto e não executado no
  roteiro do oráculo para na armadilha visível do despachante —
  nunca executa lixo em silêncio, mas também não joga.

## Documentação

Índice completo em [`docs/README.md`](docs/README.md). Os principais:

- [`docs/arquitetura-maquina-semantica.md`](docs/arquitetura-maquina-semantica.md) — as duas máquinas, o intermediário e a conversa entre elas
- [`docs/ir-semantica.md`](docs/ir-semantica.md) — formato da IR e elevação
- [`docs/oraculo-e-verificacao.md`](docs/oraculo-e-verificacao.md) — oráculo fiel e testes diferenciais
- [`docs/apresentacao-grafica.md`](docs/apresentacao-grafica.md) — 256×240→160×144, faixa Window, políticas
- [`docs/som.md`](docs/som.md) — conversão APU → canais do GBC e tick desacoplado
- [`docs/desempenho.md`](docs/desempenho.md) — orçamento de ciclos e medições
- [`docs/historico.md`](docs/historico.md) — versões 0.1–etapa 6, o que cada uma provou
- [`docs/faq-limitacoes.md`](docs/faq-limitacoes.md) — perguntas e limites
- [`docs/desenvolvimento.md`](docs/desenvolvimento.md) — guia de desenvolvimento e contribuição

## Estrutura

```
nes2gbc/
├─ crates/
│  ├─ ines/       parser iNES/NES 2.0
│  ├─ mos6502/    tabela e decodificador dos 151 opcodes oficiais
│  ├─ descobrir/  descoberta estática de código, CFG, cobertura
│  ├─ ir/         IR antiga (opcode), flags, interpretador de referência
│  ├─ semantica/  oráculo NES fiel, IR semântica, máquina GBC
│  ├─ gerar/      rebaixador IR→SM83, tradutor antigo, runtime, layout MBC5
│  ├─ sm83/       simulador SM83 para verificação
│  └─ cli/        binário nes2gbc
├─ interface-qt/  GUI Qt 6 (.nes → .gbc, relatório)
├─ ferramentas/   compilar-tudo.ps1 / compilar-tudo.sh
├─ docs/          documentação (índice em docs/README.md)
└─ runtime/       notas do runtime emitido pelo crate gerar
```

## Licença

O nes2gbc é software livre, licenciado sob a **GNU General Public
License, versão 3** (GPL-3.0-only), conforme definida pelo desenvolvedor.
O texto completo da licença está no arquivo [LICENSE](LICENSE), e os
arquivos-fonte trazem o cabeçalho com o identificador SPDX.

Os ROMs de entrada são do usuário; nenhum ROM de jogo acompanha o
projeto nem os pacotes de código-fonte, e a licença do nes2gbc não
concede nenhum direito sobre os jogos convertidos.
