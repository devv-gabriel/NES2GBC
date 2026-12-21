# nes2gbc

[Português](README.md) | [English](README.en.md) | [Español](README.es.md)

Recompilador estático de NES para Game Boy Color: lê o ROM `.nes`
fornecido pelo próprio usuário e gera um ROM `.gbc` (MBC5, somente
GBC) com código SM83 nativo — um **port** do jogo, não um emulador
rodando dentro do GBC.

A interface principal é a **GUI Qt 6** (`.nes` na entrada, `.gbc` na
saída); a CLI faz o mesmo pelo terminal. O núcleo é Rust puro, sem
dependências externas, com nomes e comentários em pt-BR. O projeto
não inclui ROM de jogo nenhum.

## A ideia: máquina semântica

A arquitetura atual é a proposta de Gabriel (19/12/2026), depois de a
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
16 KiB, CHR de 8 KiB), na cópia de Gabriel. Estado: **etapa 15** da
máquina semântica, versão **0.6.0** (fonte única em
`[workspace.package]` do `Cargo.toml`; GUI, núcleo e aba Sobre usam
a mesma): cor/mapa corrigidos (atributo da troca de cena não se
perde mais, mapa centrado, paleta viva-lcd refinada pelo ótimo
perceptual, ΔE médio 9,94→8,69 nas 64 cores), rede neural com
traces reais (leave-one-ROM-out), 13 frentes, laço fechado
divergência→contraexemplo, autotreino por ROM junto do perfil e
relato de problema na GUI — ver
[`docs/rede-neural-curriculo.md`](docs/rede-neural-curriculo.md) e
[`docs/maquina-semantica-etapa-15.md`](docs/maquina-semantica-etapa-15.md).
Aguardando reteste de cor/mapa/buracos/progressão no CGB-001.
Não é 100% — os números:

| Medição | Valor | Método |
|---|---|---|
| Título | 59,73 quadros de lógica/s | PyBoy CGB, método reconstruído da etapa 7: janela 300→360 |
| Partida | **60,43 quadros de lógica/s** | PyBoy CGB, método reproduzível: 600 quadros de lógica em 593 quadros GBC (etapa 13: 588 = 60,95/s no mesmo método; a correção de cor/mapa custa 5 quadros e segue acima dos 60,1/s do NES) |
| Som | ~99% do andamento original | tick desacoplado da lógica; loop de 25,7 s igual no hardware |
| Suíte | 150/150 testes | `cargo test --release --workspace` |
| Soak | 36.000 quadros GBC com e sem entrada, lógica avançando até o fim e Start recuperando | PyBoy CGB, ~10 min emulados |
| Cobertura da IR | 4.180 instruções em 1.401 blocos; 100% dos 3.328 endereços executados no diferencial longo | oráculo + trace unido |
| Diferencial IR × oráculo | **32.400 quadros, 0 divergências** | seis roteiros, quadro a quadro integral |

Evolução histórica da partida: 32,3/s (0.5.5, opcode a opcode) →
44,9 (etapa 3) → 47,5 (etapa 4) → 48,4 (etapa 5 integrada) → 49,4
(etapa 6, método histórico). Na etapa 7 o script reconstruído mediu
a etapa 6 em 44,74/s e a etapa 7 em 45,94/s; os métodos diferem e os
números não são diretamente comparáveis entre si. Na etapa 8 o
Antarctic revalidou idêntico (780 quadros GBC, 45,94/s, mesma
distribuição). Na etapa 10 a partida subiu para 737 quadros GBC
(48,62/s, distribuição {0: 157, 1: 569, 2: 3, 3: 7, 4: 1}) e na
etapa 11 para 587 quadros GBC (**61,05/s**, distribuição
{0: 27, 1: 522, 2: 36, 3: 1, 4: 1}, 4,6% repetidas), acima dos
60,1/s do NES nesta carga; a fase cara sustentada ficou em
130.204 T/quadro, abaixo do orçamento de 139.600 T. Na etapa 12 a
partida mediu 60,84/s, na 13 60,95/s, na 14 a ROM saiu
byte-idêntica à da 13 e na 15, com cor/mapa corrigidos, 60,43/s
(593 quadros GBC) — histórico rotulado, o estado atual é a tabela
acima. Detalhes em
[`docs/maquina-semantica-etapa-7.md`](docs/maquina-semantica-etapa-7.md)
e [`docs/maquina-semantica-etapa-8.md`](docs/maquina-semantica-etapa-8.md).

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

- **Hoje, gerando `.gbc` pelo caminho semântico**: mapper 0 (NROM,
  PRG 16/32 KiB), mapper 2 (UxROM, PRG 32–256 KiB, somente CHR RAM)
  e mapper 3 (CNROM, PRG 16/32 KiB, CHR ROM 16–64 KiB). UxROM/CNROM
  foram provados com ROMs sintéticas próprias (diferencial, PyBoy,
  soak) — nenhum jogo comercial desses mappers foi convertido ainda.
- **Mapper 1 (MMC1)**: oráculo, descoberta e IR provados com ROM
  sintética; a ROM `.gbc` do MMC1 **ainda não é gerada** e o pedido
  é recusado com erro claro. MMC3 (IRQ de varredura) é etapa futura.
  Não acredite em lista maior que esta.
- Cada jogo sai com **cobertura declarada em número** (instruções
  elevadas, saltos indiretos resolvidos por trace, o que ficou de
  fora). Descoberta de código é indecidível no geral: "qualquer ROM
  perfeito" não é uma promessa deste projeto.
- A geometria 256×240 → 160×144 perde informação por definição.
  Corte, compressão de faixa e HUD em camada Window são políticas
  com perdas declaradas — ver
  [`docs/apresentacao-grafica.md`](docs/apresentacao-grafica.md).

## Como compilar

### Windows (máquina do Gabriel: Qt 6.12.1 MinGW em `C:\Qt`)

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
sintética de teste e relatório salvável. Há seletor de **perfil de
configuração** (automático, genérico, por mapper, jogo conhecido ou
arquivo `.perfil` — ver [`docs/perfis.md`](docs/perfis.md)) e seletor
de idioma pt/en/es. Na etapa 15 a GUI ganhou o painel **rede neural
desta ROM** (13 frentes com precisão/regra/confiança, treinar,
exportar/importar o perfil treinado), o botão **Relatar problema
nesta ROM** (9 categorias, lista com estados
relatado/corrigido/aguardando reteste/confirmado/persiste), **Sobre**
(versão, desenvolvedor, e-mail, repositório, licença e origem do
código) e **Manual** embutido nos três idiomas. A GUI chama o núcleo
Rust que fica ao lado dela em `dist\` e confere se a versão dele é a
mesma dela.

### Linha de comando

```bash
cargo test
cargo build --release
./target/release/nes2gbc analisar jogo.nes --detalhes
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica
./target/release/nes2gbc perfil jogo.nes
./target/release/nes2gbc perfil exportar jogo.nes jogo.perfil
./target/release/nes2gbc construir jogo.nes jogo.gbc --semantica --perfil jogo.perfil --ajuste espelhamento=vertical
./target/release/nes2gbc explicar jogo.nes '$C000'
./target/release/nes2gbc gerar-rom-teste teste.nes
./target/release/nes2gbc gerar-rom-teste-uxrom uxrom.nes
./target/release/nes2gbc gerar-rom-teste-cnrom cnrom.nes
./target/release/nes2gbc gerar-rom-teste-mmc1 mmc1.nes
./target/release/nes2gbc rede treinar jogo.nes
./target/release/nes2gbc rede estado jogo.nes
./target/release/nes2gbc rede exportar jogo.nes jogo-treinado.perfil
./target/release/nes2gbc relato registrar jogo.nes --categoria cor --descricao "cores incorretas"
./target/release/nes2gbc relato listar jogo.nes
./target/release/nes2gbc versao
```

- `analisar` — parser iNES/NES 2.0, descoberta de código, cobertura
  e veredito de risco (saltos indiretos não resolvidos aparecem).
- `construir --semantica` — o caminho atual: oráculo executa o
  roteiro, eleva para a IR e rebaixa para SM83 nativo.
  Sem `--semantica`, usa o tradutor opcode a opcode antigo (0.5.5),
  só mapper 0, mantido para comparação. `--sobrescrever` permite
  substituir a saída existente. A GUI já chama o caminho semântico.
- `perfil` — mostra o perfil de configuração detectado/resolvido do
  ROM (camadas padrão → mapper → jogo por CRC32 → escolhido →
  `--ajuste`), com a origem de cada decisão; `perfil exportar` grava
  o resolvido como `.perfil` editável. Formato completo em
  [`docs/perfis.md`](docs/perfis.md).
- `rede treinar|estado|exportar|importar|trace` — autotreino por ROM
  (estado local versionado junto do perfil, 100% local) e corpus de
  traces reais; `relato registrar|listar|estado` — problemas
  relatados nesta ROM, que entram como contraexemplo/prioridade e
  aparecem no relatório da conversão seguinte. Contrato completo em
  [`docs/rede-neural-curriculo.md`](docs/rede-neural-curriculo.md).
- `explicar` — o que um endereço é (código, dado, tabela) e como
  entra na conversão.
- `gerar-rom-teste[-uxrom|-cnrom|-mmc1]` — ROMs sintéticas próprias
  para exercitar a ferramenta e a troca de banco sem ROM de jogo.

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

- Mappers gerando `.gbc`: 0/NROM, 2/UxROM (só CHR RAM) e 3/CNROM,
  provados com sintéticas; MMC1 só oráculo/IR, sem `.gbc`; sem MMC3.
- Partida a 60,43/s no método reproduzível (etapa 15), acima dos
  60,1/s do NES nesta carga; sem precisão de ciclos do NES
  (temporização por quadro/efeito, sprite 0 aproximado). Sob
  backlog o render da faixa HUD pode atrasar alguns quadros
  (placar/tempo).
- Cor exata só o CGB-001 confirma (ΔE é medido contra referência
  declarada no PC, não contra o LCD do aparelho); buracos da pista
  e progressão de fase seguem pendentes de prova no hardware.
- Rede neural: classificar não é materializar — as frentes novas
  (ilegais, mapper/IRQ, câmera do jogador, DMC/partitura, SRAM,
  especiais) são triagem; o corpus sintético não transfere para
  ROM real (≈0% em várias frentes no leave-one-ROM-out) e
  `rotinas` em trace real é fraco (5,5%). Nenhuma frente ligada
  muda a ROM sem porta de prova determinística.
- Compressão da faixa de HUD/logo (28→20 colunas) deforma texto —
  logo sem espaço entre as palavras, REST/SPEED apertados.
- Sprites 64 (NES) → 40 (GBC), 10 por linha; corte lateral/vertical
  da cena é política em aberto.
- Som: envelope/length aproximados, sem DMC e sem sweep (o jogo de
  referência não usa; outros jogos podem precisar).
- HUD/título/cor/mapa corrigidos no emulador, **aguardando reteste
  no CGB-001**; SameBoy/BGB não disponíveis neste ambiente; GUI da
  etapa 15 ainda não compilada no Windows de Gabriel.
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
- [`docs/historico.md`](docs/historico.md) — versões 0.1–etapa 15, o que cada uma provou
- [`docs/rede-neural-curriculo.md`](docs/rede-neural-curriculo.md) — currículo da rede neural, traces reais, autotreino e relato (etapas 14–15)
- [`docs/faq-limitacoes.md`](docs/faq-limitacoes.md) — perguntas e limites
- [`docs/desenvolvimento.md`](docs/desenvolvimento.md) — guia de desenvolvimento e contribuição
- [`docs/perfis.md`](docs/perfis.md) — perfis de configuração: formato `.perfil`, chaves, precedência e erros

Documentação também em [inglês](docs/en/README.md) e
[espanhol](docs/es/README.md); o português é o idioma principal e
os relatórios de etapa ficam em pt-BR.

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
│  ├─ perfil/     perfis de configuração (precedência, formato .perfil)
│  ├─ rede_neural/ rede neural local própria (13 frentes, laço fechado)
│  └─ cli/        binário nes2gbc
├─ interface-qt/  GUI Qt 6 (.nes → .gbc, relatório)
├─ ferramentas/   compilar-tudo.ps1 / compilar-tudo.sh
├─ docs/          documentação (índice em docs/README.md)
└─ runtime/       notas do runtime emitido pelo crate gerar
```

## Licença

O nes2gbc é software livre, licenciado sob a **GNU General Public
License, versão 3** (GPL-3.0-only), conforme definida por Gabriel.
Desenvolvedor: **Gabriel Santos** (dev.os@outlook.com) —
<https://github.com/devv-gabriel/NES2GBC>. O texto completo da
licença está no arquivo [LICENSE](LICENSE), e os arquivos-fonte
trazem o cabeçalho com o identificador SPDX.

Origem do código: código próprio do projeto; o núcleo Rust não tem
dependências externas (só os crates do workspace, ver `Cargo.lock`)
e a rede neural é própria e local. A GUI usa **Qt 6**
(Core/Gui/Widgets, licença LGPL v3 do Qt — biblioteca ligada, não
código copiado). NESdev Wiki e Pan Docs foram consultados como
referência de hardware, sem cópia de código; PyBoy/FCEUX são só
ferramentas de teste fora do produto. A aba **Sobre** da GUI declara
o mesmo.

Os ROMs de entrada são do usuário; nenhum ROM de jogo acompanha o
projeto nem os pacotes de código-fonte, e a licença do nes2gbc não
concede nenhum direito sobre os jogos convertidos.
