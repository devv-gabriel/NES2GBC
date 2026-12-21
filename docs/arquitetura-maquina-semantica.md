# Arquitetura da máquina semântica

Documento central do nes2gbc atual. A proposta é de Gabriel
(19/12/2026): duas máquinas semânticas fiéis — NES e GBC — rodando
como **um sistema só no PC**, conversando entre si, gerando um
intermediário e dele uma ROM `.gbc` nativa. Nada de emulador dentro
do GBC (descartado por medição, ver [`desempenho.md`](desempenho.md))
e nada de tradução código por código (diagnóstico em
[`maquina-semantica.md`](maquina-semantica.md)).

```
ROM .nes
   │
   ▼
┌──────────────────────────────┐   efeitos, estado, trace
│ máquina semântica do NES     │ ───────────────────────┐
│ (oráculo fiel: CPU+PPU+APU)  │                        ▼
└──────────────────────────────┘              ┌──────────────────┐
   ▲ perguntas de significado                 │ intermediário    │
   │                                          │ semântico (IR)   │
┌──────────────────────────────┐   custo T    └────────┬─────────┘
│ máquina semântica do GBC     │ ◄─────────────────────┘
│ (capacidades do alvo)        │   reescrita onde não cabe
└──────────────────────────────┘
   │
   ▼  rebaixador IR → SM83
ROM .gbc nativa (MBC5, velocidade dupla)
```

## 1. Máquina semântica do NES (oráculo)

`crates/semantica/src/oraculo.rs` (~2.300 linhas, Rust puro, pt-BR).
É um modelo executável fiel do NES, sem limite de tempo real:

- **CPU 6502 completa**: 151 opcodes oficiais, flags exatas, bug de
  página do `JMP` indireto, NMI/IRQ entre instruções.
- **PPU**: registradores loopy v/t/x/w, buffer de leitura `$2007`,
  paleta e espelhos, DMA de OAM (513/514 ciclos), temporização
  262×341, VBlank/NMI, sprite 0 hit por sobreposição real de pixels.
  Espelhamento vertical forçado só nos CRC32 conhecidos do Antarctic
  Adventure, cujo cabeçalho diz horizontal contra a placa
  KONAMI-NROM-128 — correção escopada por checksum, outros jogos
  mantêm o comportamento do cabeçalho.
- **APU**: length counters, envelope, frame counter com IRQ, joypads.
  DMC só registradores, declarado.
- **Saída por quadro** (`QuadroReferencia`): RAM, OAM, paleta, hash
  de VRAM, efeitos tipados ordenados, escritas de APU, registradores
  e ciclos — a verdade de referência para o diferencial.
- **Trace completo** de execução, que guia a descoberta de código
  (saltos indiretos resolvidos pelo que realmente executou).

Medido no Antarctic Adventure: roteiro determinístico de 1.800
quadros (título, Start, partida com direcional) em 2,60 s
(**~691 quadros/s**, ~11,5× tempo real), 17,3 milhões de instruções,
2.904 endereços distintos executados. Validação externa contra o
FCEUX 2.6.5 headless e limites dessa comparação em
[`oraculo-e-verificacao.md`](oraculo-e-verificacao.md).

## 2. Intermediário semântico (IR)

`crates/semantica/src/ir_semantica.rs`. Representa **significado**,
não forma de instrução. Formato detalhado em
[`ir-semantica.md`](ir-semantica.md). Em resumo:

- Blocos básicos com sucessores tipados (queda, ramo, chamada,
  retorno, salto indireto com alvos conhecidos).
- Operações semânticas dos 56 mnemônicos, com flags e efeitos
  classificados por domínio: vídeo (`EscreverVRAM` com janela de
  tempo, `DefinirRolagem`, `TransferirOAM`, máscara/controle da
  PPU), som (`EscritaAPU`), controle (`LerJoypad`), memória.
- Contratos de chamada e orçamento de tempo por quadro carregados
  junto, para a máquina do GBC poder responder custo.
- Cobertura declarada em número: no jogo de referência, 4.180
  instruções elevadas em 1.401 blocos; 51,90% da PRG é código;
  100% dos endereços executados no roteiro foram elevados; 1 salto
  indireto não executado no roteiro, declarado.

## 3. Máquina semântica do GBC (alvo)

`crates/semantica/src/maquina_gbc.rs`. Catálogo fiel das capacidades
do hardware alvo, cada uma com custo em ciclos T e limite:

- BG/Window, 40 sprites (10 por linha), GDMA/HDMA, paletas RGB555,
  bancos de VRAM/WRAM, MBC5, DMA de OAM, canais de som CH1–CH4,
  velocidade dupla, prazo de VBlank de 4.560 dots explícito.
- API de conversa com a IR: `avaliar_efeito` responde
  cabe/custo/reescrita (ex.: DMA de OAM do NES não cabe como está —
  64 sprites contra 40 exige política de corte); `avaliar_bloco`
  detecta padrões fundíveis (par de latch, laço de cópia);
  `custo_por_quadro` confronta o trabalho estimado com o orçamento
  de ~139.600 ciclos T por quadro do NES.
- Onde não cabe, a IR é **reescrita antes de gerar código** — a
  perda vira política explícita, não defeito descoberto no aparelho.

O modelo de custo é conservador (superestimou ~50% o medido na
etapa 3; recalibrado nas etapas seguintes) e serve para mirar onde
dói, não para prometer quadros/s. Quem promete é a medição no
emulador e no hardware.

## 4. Rebaixador IR → SM83

`crates/gerar/src/rebaixar.rs`. Gera o código do jogo a partir da IR
(não mais do tradutor opcode a opcode):

- Alocação de registradores por bloco: estado do 6502 residente
  (A/X/Y/P em B/C/D/E), flags N/Z preguiçosas dentro do bloco só
  onde há prova de exatidão — em ponto observável, o estado é exato.
- Fronteiras de NMI só em cabeça de laço e saltos indiretos; fila de
  NMI com teto; apresentação só no VBlank.
- **Rotinas geradas específicas por efeito** (controle/máscara/
  rolagem/endereço e escrita de VRAM/OAM/DMA/APU/joypad) chamando
  direto os corpos de materialização — morreu o shim genérico que
  interpretava registrador da PPU em tempo de execução no caminho
  principal. A rede genérica sobrou só para acesso dinâmico
  (137 de 4.180 nós no jogo de referência, incluindo o driver de
  som indexado `STA $4000,X`, declarado).
- Layout MBC5 multi-banco, boot em velocidade dupla, cabeçalho
  somente-GBC ($C0) com checksums conferidos.
- Código gerado menor que o do caminho antigo: 64.002 bytes/5
  bancos contra 76.822/11 da 0.5.5 (etapa 3).

O runtime de apresentação (ISR de VBlank, faixa Window, som) vive
em `crates/gerar/src/runtime.rs` e é descrito em
[`apresentacao-grafica.md`](apresentacao-grafica.md) e
[`som.md`](som.md).

## 5. Verificação contínua

Quatro camadas, nenhuma substituindo a outra:

1. **Diferencial IR × oráculo** quadro a quadro (1.800 quadros,
   0 divergências no roteiro de referência).
2. **Suíte do workspace** (150 testes na etapa 15; 114 na etapa 8): flags exaustivas de
   ADC/SBC/CMP, descoberta, elevação, máquina GBC, integração.
3. **Emulador externo fiel** (PyBoy modo CGB): título, Start,
   partida, HUD, som capturado, soak de 36.000 quadros, desempenho
   em carga fixa.
4. **Hardware real** (CGB-001 + GB Pro+ REV.H): vídeo do aparelho —
   já provou boot/partida/som e já pegou defeitos que o emulador
   não mostrava (HUD ausente, título degradado; etapa 6).

Detalhes e limites de cada camada em
[`oraculo-e-verificacao.md`](oraculo-e-verificacao.md).

## 6. O que se reaproveitou da era opcode a opcode

Descoberta de código e tabela de opcodes, montador SM83 e layout de
bancos, conversões provadas (paleta, tiles, atributos, formato de
OAM, APU→canais com validação por áudio), conhecimento do jogo de
referência (espelhamento, uso real da APU, HUD/logo), GUI/CLI e
suíte. Morreram como caminho principal: tradução instrução a
instrução (`crates/gerar/src/traduzir.rs`, mantido para comparação)
e o runtime genérico de registradores.

## 7. Riscos e limites da arquitetura

- Descoberta de código é indecidível no geral: cobertura é número
  declarado por jogo, e salto para código não descoberto para na
  armadilha visível.
- Geometria 256×240→160×144 não tem solução mágica; a perda é
  política explícita escolhida com capturas comparativas.
- Sprites 64→40, temporização fina (splits, IRQ de mapper) e teto
  de velocidade do código rebaixado são limites reais, medidos a
  cada etapa — hoje a partida do Antarctic está a 48,62/s pelo
  método reconstruído contra 60,1/s do NES.
- Mappers gerando `.gbc` (desde a etapa 8, estado atual etapa 15): 0/NROM, 2/UxROM (só CHR RAM) e
  3/CNROM, provados com ROMs sintéticas; identidade da IR é por
  banco físico. MMC1 tem oráculo/descoberta/IR provados, sem
  rebaixamento ainda; MMC3 é etapa futura declarada.
