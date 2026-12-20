# Máquina semântica — etapas 1 e 2 executadas

Continuação de `ARQUITETURA-MAQUINA-SEMANTICA.md` (proposta de Gabriel:
as duas máquinas semânticas rodam no PC, conversam entre si e geram o
intermediário; nada de emulador dentro do GBC). Este documento registra as
etapas 1 e 2 do plano, com números medidos. **Não é o port completo nem
promete 60/s** — isso é etapa posterior (máquina do GBC + rebaixador).

Código: crate novo `crates/semantica` (Rust puro, pt-BR), na árvore do
projeto, sem alterar os crates existentes além de registrar o membro no
`Cargo.toml` do workspace.

## Etapa 1 — Oráculo NES fiel no PC (`src/oraculo.rs`, ~2.300 linhas)

Modelo executável de CPU 6502 + PPU + APU + mapper 0, sem limite de tempo
real:

- **CPU**: 151 opcodes oficiais, flags exatas, bug de página do JMP
  indireto, BRK/RTI, NMI/IRQ amostrados entre instruções, reset com
  SP=$FD/I=1. Ordem de fase: relógio avança os ciclos base, os efeitos no
  barramento acontecem, extras/DMA avançam no fim — é o que destrava o
  polling `LDA $2002 / BPL` com NMI ligado do Antarctic Adventure.
- **PPU**: loopy v/t/x/w completos, $2000–$2007 com espelhos, buffer de
  leitura $2007, paleta com espelhos, nametables com espelhamento
  horizontal/vertical/quatro telas, OAM + DMA $4014 (513/514 por
  paridade), timing 262×341, vblank 241/1, NMI por borda e ao habilitar
  durante o vblank, skip de dot em quadro ímpar, sprite 0 hit por
  sobreposição real de pixels opacos (pré-calculado por scanline).
  Espelhamento: cabeçalho, exceto os CRC32 conhecidos do Antarctic
  Adventure (placa KONAMI-NROM-128 vertical contra o cabeçalho horizontal
  da tradução de Gabriel, CRC32 PRG+CHR `36024195`).
- **APU**: registradores $4000–$4017, length counters com tabela real,
  envelope, frame counter 4/5 passos com IRQ, $4015, joypads com shift
  register. DMC só registradores, sem busca de amostras (o Antarctic não
  usa; declarado).
- **Saída por quadro** (`QuadroReferencia`): RAM 2 KiB, OAM, paleta, hash
  da VRAM, sequência ordenada de efeitos tipados (PPU/APU/DMA/joypad),
  escritas da APU, registradores e ciclos. **Trace**: endereços
  executados, contagens e alvos de saltos indiretos observados.

### Medição no Antarctic Adventure de Gabriel

Roteiro determinístico de 1.800 quadros (título, Start nos quadros
120–129, partida com direcional variando), release:

- 1.800 quadros em 2,60 s (**~691 quadros/s**, ~11,5× tempo real);
  17.291.643 instruções executadas; 2.904 endereços distintos.
- Handler de NMI ($F294) executado 1.798 vezes no roteiro só-título.
- 207 escritas na APU e 233.931 efeitos de dispositivo no período.
- Saltos indiretos observados: `$E38A` com 5 alvos e `$F76B` (despachante)
  com 29 alvos — resolvidos pelo trace, não chutados.

### Validação externa (FCEUX 2.6.5 headless via Xvfb + Lua)

Mesmo roteiro de botões, ROM com cabeçalho corrigido para vertical no
FCEUX (a placa real), RAM comparada:

- Trechos longos com soma da RAM diferindo de **1** (byte de padrão de RAM
  inicial do FCEUX contra RAM zerada do oráculo) e PC no mesmo laço de
  espera ($F291).
- Quadro 300 da partida: **4 bytes diferentes de 2.048** (contadores/fase
  e pilha).
- Contagem de NMI em 1.800 quadros só-título: FCEUX 1.795, oráculo 1.798.
- **Limite honesto**: em quadros posteriores de partida/attract o estado
  diverge (centenas de bytes no quadro 600). Causas candidatas não
  separadas ainda: padrão de RAM inicial, fase de amostragem da fronteira
  de quadro e temporização fina. O oráculo **não** é declarado idêntico ao
  FCEUX; é uma referência executável com divergência medida e localizada.
  ROMs de teste públicas (nestest etc.) não estavam no ambiente; a
  validação de dispositivo é por testes sintéticos próprios (17 testes do
  oráculo) + esta comparação externa.

## Etapa 2 — IR semântica + elevador + interpretador

- **`src/ir_semantica.rs`** (~1.280 linhas): IR explícita em pt-BR —
  `Fonte`/`Destino`/`Registrador`/`Condicao`, `Operacao` semântica
  cobrindo os 56 mnemônicos, `EfeitoClassificado` por domínio (controle/
  máscara da PPU, rolagem, VRAM, OAM/DMA, APU, joypad, acesso dinâmico só
  quando a faixa alcançável toca registrador), blocos básicos com
  sucessores tipados e `descrever()` legível, ex.:
  `$C003: armazenar A em $2001 ; efeito: definir a máscara da PPU ($2001)`.
- **Elevador** guiado por descoberta estática + trace do oráculo
  (canonizando o espelho NROM-16K). Endereço executado fora da PRG ou não
  decodificável é erro declarado, nunca chute.
- **`src/interpretador_ir.rs`** (~780 linhas): executa a IR com semântica
  de CPU **própria**, separada da CPU do oráculo; do oráculo usa só o
  barramento/dispositivos como modelo de hardware. PC fora da IR é erro
  claro de cobertura.

### Cobertura medida (Antarctic Adventure, trace de 1.800 quadros)

- **4.180 instruções elevadas em 1.401 blocos**; 8.503 de 16.384 bytes da
  PRG são código (**51,90%**); 7.881 bytes não-código (dados/tabelas/CHR
  não contam aqui).
- Trace: **2.904/2.904 endereços executados elevados (100%)**.
- Saltos indiretos não resolvidos estaticamente: 3; resolvidos pelo
  trace: 2 instruções (34 alvos observados no total). O terceiro não
  executou no roteiro — continua declarado, não resolvido.
- Alvos fora da ROM: 0. Conflitos de sobreposição: 1 (declarado).

### Diferencial IR × oráculo

Mesmo roteiro, quadro a quadro, comparando `QuadroReferencia` inteiro
(RAM, OAM, paleta, hash de VRAM, efeitos, escritas APU, registradores,
ciclos):

- **1.800 quadros, 0 divergências** (roteiro com Start e partida) e
  1.800 quadros, 0 divergências no roteiro só-título.
- O diferencial prova CPU + elevação; o modelo de dispositivos é
  compartilhado entre os dois lados e, portanto, **não** é provado por
  ele — vale a validação externa acima, com o limite declarado.

## Testes

- `cargo test -p semantica`: **27/27** (17 oráculo, 9 IR/interpretador,
  1 adicional), 0 warnings.
- `cargo test --workspace`: **101/101** em todos os crates.
- Reproduzir os números:
  `cargo run --release -p semantica --bin relatorio -- <rom.nes> 1800`
  (opções `--somente-titulo`, `--despejar <arquivo>`,
  `--despejar-ram <prefixo>`).

## Limites e próxima etapa

- Só mapper 0; DMC sem amostras; sprite overflow simplificado; IRQ/NMI
  amostrados entre instruções (não cycle-exact); rolagem/máscara no meio
  do scanline não recalculam o sprite 0 daquele scanline.
- Divergência tardia contra o FCEUX ainda não separada em causa (acima).
- Código não alcançado pelo roteiro (fases/telas não visitadas, o salto
  indireto que não executou) continua risco declarado: cobertura é do
  roteiro medido, não do jogo inteiro em todas as entradas.
- Próxima etapa do plano: máquina semântica do GBC (catálogo de
  capacidades com custo) + rebaixador da IR para SM83 nativo, com custo
  estimado por quadro antes de qualquer promessa de desempenho.
