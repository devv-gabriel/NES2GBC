# nes2gbc — etapa 8: mappers 2 (UxROM), 3 (CNROM) e 1 (MMC1, parcial)

Base: etapa 7. Meta declarada: troca de banco de ponta a ponta —
oráculo aprende o mapper, elevação/rebaixamento cientes de banco,
máquina GBC responde com MBC5 — validada **somente com ROMs
sintéticas próprias**, sem nenhum ROM comercial. Depois, se coubesse,
MMC1 com o mesmo rigor. Fechamento com auditoria completa e
revalidação do Antarctic Adventure sem regressão.

**Resultado em uma frase:** UxROM e CNROM geram `.gbc` provado no
PyBoy CGB (troca visível, contadores por banco, soak de 36.000
quadros GBC); MMC1 tem oráculo, descoberta e IR com diferencial
provado, mas **a ROM `.gbc` do MMC1 ainda não é gerada**; o Antarctic
revalidou idêntico à etapa 7 (45,94/s pelo método reconstruído — não
é 60,1/s e não é 100%).

## Escopo provado, exatamente

| Mapper | Escopo validado | Prova |
|---|---|---|
| 0/NROM | PRG 16/32 KiB, CHR ROM 8 KiB ou CHR RAM | Antarctic Adventure (etapas 1–7, revalidado) |
| 2/UxROM | PRG 32–256 KiB (bancos de 16 KiB, quantidade potência de 2), janela `$8000–$BFFF` comutável, último banco fixo em `$C000–$FFFF`, **somente CHR RAM** | ROM sintética própria: diferencial 400 quadros, `.gbc` no PyBoy, soak |
| 3/CNROM | PRG 16/32 KiB, CHR ROM 16–64 KiB (bancos de 8 KiB, potência de 2) | ROM sintética própria: diferencial 400 quadros, `.gbc` no PyBoy, soak |
| 1/MMC1 | PRG 32–128 KiB, CHR ROM 8–64 KiB ou CHR RAM — **só oráculo + descoberta + IR** | ROM sintética própria: diferencial 400 quadros; gerar `.gbc` é recusado com erro claro |
| demais | — | recusados com o motivo (`ines::validar_mapper`) |

Placas UxROM com CHR ROM, quantidades de bancos fora de potência de
2 e tamanhos fora das faixas acima são recusados, não aproximados.

## O que mudou na arquitetura

O problema central era identidade: nós da IR eram chaveados só pelo
endereço de CPU, e o mesmo `$8000` em bancos diferentes colidia.

- **Identidade por banco**: `(banco_fisico_prg, endereco_cpu)` na
  descoberta, na IR, no trace do oráculo e no rebaixador. Chamadas
  entre bancos, código por banco e CHR por banco usam essa
  identidade; alvo ambíguo na janela comutável cai no despachante
  com o banco corrente, nunca num palpite.
- **Oráculo**: estado de mapper UxROM/CNROM/MMC1, CHR mapeada em
  bancos de 4 KiB, espelhamento dinâmico do MMC1, conflito de
  barramento UxROM/CNROM modelado (`efetivo = valor & byte_da_rom`),
  efeito `EscritaMapper` e bancos PRG/CHR no `QuadroReferencia` —
  o diferencial prova também o estado do mapper, quadro a quadro.
- **MMC1**: registrador serial de 5 bits (bit 7 reseta e força PRG
  fixo-alto), controle com espelhamento tela única/vertical/
  horizontal, modos PRG 32 KiB/fixo-baixo/fixo-alto, CHR 8 KiB ou
  4+4 KiB. Limitação declarada: escrita em ciclos consecutivos
  (truque de RMW) não é modelada; cada escrita conta um bit.
- **Runtime GBC/MBC5**: estado do mapper em WRAM; leitura UxROM da
  janela comutável pelo banco corrente; despachante com tabela por
  banco PRG (sem o cache só-endereço, que seria errado entre bancos);
  CNROM com CHR **pré-convertida na geração** — trocar de banco CHR
  é GDMA de 8 KiB com LCD desligada após esperar o VBlank, não
  reconversão tile a tile.
- **Descoberta estática** de janela comutável é sobre-aproximação
  declarada (alvo vindo do banco fixo é seguido em todos os bancos
  comutáveis); a evidência autoritativa do executado é o trace do
  oráculo, como no mapper 0.

## ROMs sintéticas e provas

Geradas pelo próprio projeto (`gerar-rom-teste-uxrom`,
`gerar-rom-teste-cnrom`, `gerar-rom-teste-mmc1`; código em
`crates/semantica/src/roms_sinteticas.rs`), sem conteúdo de jogo:
cena com faixa de tiles, troca de cena a cada 32 quadros no NMI,
contadores e marcadores por banco em RAM.

| Prova | UxROM | CNROM | MMC1 |
|---|---|---|---|
| Diferencial oráculo × IR | 400 quadros, 0 divergências | 400, 0 | 400, 0 |
| Bancos visitados | PRG comutável {0,1,2}, fixo 3 | CHR {0,1,2,3} | PRG {0,1,2}/fixo 3, CHR0 {0,1,2,3}, CHR1 = 1 |
| `.gbc` gerado | 512 KiB, MBC5 | 256 KiB, MBC5 | recusado (declarado) |
| PyBoy CGB | cenas 0/1/2 visíveis, banco PRG do runtime 0→1→2, marcadores `$B0/$B1/$B2` | cenas 0–3 visíveis (sólido/xadrez/listras H/listras V), banco CHR 0→1→2→3 | captura do oráculo (não é `.gbc`) |
| Soak PyBoy | 36.000 quadros GBC = 36.000 de lógica, contadores 120/120/120 | 36.000 GBC = 34.909 de lógica (~58,2/s com troca de CHR a cada 32 quadros), sem congelar | — |

Conflito de barramento provado em teste: escrever em endereço cujo
byte da ROM mascara o valor não troca o banco; escrever em `$BFFF`
(`$FF`) troca. No CNROM, a troca de CHR custa a espera do VBlank +
GDMA com LCD desligada: na sintética, que troca a cada 32 quadros,
isso custa ~1.091 quadros GBC em 36.000. **Split de CHR no meio da
varredura não é suportado** — a troca vale para o quadro seguinte,
não para a linha corrente. Antes da pré-conversão, a mesma sintética
media 32.000 quadros de lógica em 36.000 GBC; com GDMA, 34.909.

Banco inicial UxROM: determinístico 0 no oráculo e na ROM gerada. No
hardware real o banco inicial é indefinido; jogo correto inicializa
o registrador antes de usar a janela, e a sintética faz isso.

## Antarctic Adventure: revalidação sem regressão

Mesmo método reconstruído da etapa 7, reproduzido nesta etapa na ROM
da etapa 7 antes de medir a nova (título alinhado por 360 quadros de
lógica, Start por 10, partida de 600 quadros de lógica, contador de
lógica do runtime lido no PyBoy CGB):

| Medição | Etapa 7 (remedida) | Etapa 8 |
|---|---:|---:|
| Título, janela 300→360 | 60 quadros de lógica em 60 GBC = 59,73/s | idêntico |
| Partida, 600 de lógica | 780 quadros GBC = 45,94/s | **780 = 45,94/s** |
| Distribuição por quadro GBC | {0:217, 1:541, 2:12, 3:5, 4:5} | idêntica |
| Telas repetidas | 217/780 = 27,8% | 27,8% |

A discrepância histórica continua explicada, não escondida: 49,36/s
da etapa 6 foi outro método/alinhamento; pelo método reconstruído a
etapa 6 mede 44,74/s (801 quadros GBC) e as etapas 7 e 8 medem
45,94/s (780). Não houve queda de 49,4 para 45,9.

- Capturas PyBoy: título completo, menu (SELECT cicla LEVEL 1→2→3→1),
  mapa ANTARCTICA, partida com HUD 1P/HI/STAGE/TIME/REST/SPEED.
- Áudio na mesma rota curta nas duas ROMs: RMS 7,235 × 7,234, pico
  45 × 45, mesmos 1.072 quadros de lógica em 1.800 quadros GBC —
  tick desacoplado sem regressão (andamento ~99% já provado).
- Soak: 36.000 quadros GBC com pulsos de Start/direita, 31.036
  quadros de lógica, sem congelar.
- Suíte: **114/114** testes (`cargo test --workspace`; eram 109, +5
  das ROMs sintéticas/mappers).

## Limites honestos

- **Não é 60,1/s e não é 100%.** Partida do Antarctic a 45,94/s pelo
  método reconstruído; 27,8% de telas repetidas; gargalo de
  distribuição da etapa 7 continua aberto.
- **MMC1 sem ROM gerada.** Oráculo/descoberta/IR provados; falta o
  rebaixamento (registrador serial no runtime, modos PRG/CHR e
  espelhamento dinâmico na apresentação) — é a próxima etapa natural,
  não suporte existente.
- UxROM só com CHR RAM; CNROM sem split de CHR; despachante UxROM
  sem cache (custo de chamada entre bancos maior que no NROM).
- Validação dos mappers novos é com ROM sintética própria: nenhum
  jogo comercial UxROM/CNROM/MMC1 foi convertido ou provado. Jogo
  real pode exercitar caminhos que a sintética não exercita
  (cobertura continua declarada em número por ROM).
- Sem SameBoy/BGB neste ambiente (não encontrados no PATH — ver
  relatório de auditoria); sem reteste no hardware CGB-001 + GB Pro+
  REV.H nesta etapa; HUD/título da etapa 6 seguem aguardando esse
  reteste. GUI Windows não compilada neste ambiente.
- Envelope/length de som aproximados, sem DMC/sweep; sprite 0
  aproximado; compressão da faixa deforma HUD/logo; sprites 64→40.
- Fases avançadas, fim de fase, Game Over rotulado, pausa e LEVEL
  1/2/3 como variável identificada continuam sem prova no
  diferencial longo do Antarctic.
