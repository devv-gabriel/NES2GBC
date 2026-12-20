# Máquina semântica — etapa 3 executada

Continuação de `ARQUITETURA-MAQUINA-SEMANTICA.md` (proposta de Gabriel:
as duas máquinas semânticas rodam no PC, conversam entre si e geram o
intermediário; nada de emulador dentro do GBC) e de
`maquina-semantica-etapas-1-2.md` (oráculo + IR). Esta etapa entrega a
**máquina semântica do GBC** e o **rebaixador IR → SM83 nativo**, e gera
o Antarctic Adventure de Gabriel por esse caminho novo.

**Não é 100% nem 60/s.** A partida medida foi de ~32 para ~45 quadros de
lógica/s no mesmo método/carga (abaixo); o orçamento de 139,6 mil
ciclos T/quadro continua estourado na estimativa e na medição. Limites
declarados no fim.

## O que foi implementado

### Máquina semântica do GBC (`crates/semantica/src/maquina_gbc.rs`)

Catálogo de capacidades com custo em ciclos T e limite físico: BG
32×32 com atributos por tile (VRAM banco 1), Window/faixa com corte
STAT/LYC, 40 sprites e 10/linha, GDMA (16 bytes/8 T), HDMA (16
bytes/16 T em velocidade dupla), paletas RGB555 (8 BG + 8 OBJ), bancos
de VRAM/WRAM, MBC5, DMA de OAM FF46, canais CH1–CH4, velocidade dupla
(8.388.608 T/s) e interrupções.

API de conversa com a IR:

- `avaliar_efeito(efeito)` → cabe ou não, custo estimado, capacidade e
  reescrita proposta/aplicada. Ex.: DMA de OAM **não cabe** como está
  (64 sprites do NES > 40 do GBC) e exige a política de corte
  `CorteSprites { de: 64, para: 40 }`; cada efeito estático de
  PPU/APU/joypad recebe `ShimEspecifico`.
- `avaliar_bloco(bloco)` → custo do bloco e padrões detectados: par de
  latch $2005/$2006 fundível (proposta; exige prova de w=0 na entrada,
  que a análise ainda não fecha — **não aplicada**), laço de cópia para
  $2007 candidato a bloco desenrolado (proposta; HDMA direto não serve
  porque a fonte é a lógica do jogo e o destino é a sombra — **não
  aplicada**), corte de sprites.
- `custo_por_quadro(programa, trace, quadros)` → custo estimado por
  quadro de lógica (código via trace do oráculo × custo por nó, mais
  apresentação) contra o orçamento de ~139.600 T, declarando onde
  estoura, quais efeitos não cabem e as reescritas propostas.

### Rebaixador IR → SM83 (`crates/gerar/src/rebaixar.rs`)

- Entrada é a IR semântica elevada (blocos, operação, efeito
  classificado). Seleção de código por padrão semântico/efeito; a
  geração do código do jogo **não** vem de `traduzir.rs` (que continua
  existindo como caminho antigo da 0.5.5).
- **Alocação de registradores por bloco**: estado do 6502 residente nos
  registradores do SM83 durante o bloco (B=A, C=X, D=Y, E=P; S na
  HRAM), como a 0.5.4 já fazia globalmente.
- **Flags N/Z preguiçosas dentro do bloco, só com prova**: o produtor
  (registrador residente ou constante) fica anotado; N/Z materializam
  em E uma vez, na saída do bloco ou antes de quem lê P (PHP, JSR,
  RTS, JMP indireto, fronteira de NMI). Se a análise prova que N/Z são
  sobrescritas antes de qualquer leitura e de qualquer fronteira, não
  materializam nunca. Carry/overflow materializam sempre (ADC/SBC/
  ROL/ROR seguintes leem o carry de E).
- **Shims gerados específicos por efeito daquele jogo**: para cada
  efeito estático presente no programa, gera-se uma rotina própria no
  banco 0 chamando direto o corpo de materialização provado da 0.5.5.
  No Antarctic foram **13 shims (130 bytes)**: `definir_controle_ppu`,
  `definir_mascara_ppu`, `definir_rolagem`, `definir_endereco_vram`,
  `escrever_vram`, `definir_endereco_oam`, `ler_estado_ppu`,
  `transferir_oam`, `escrever_apu_4015`, `escrever_apu_4017`,
  `escrever_joypad`, `ler_joypad_0`, `ler_joypad_1`. Não há
  interpretação de registrador da PPU/APU em tempo de execução no
  caminho principal. A rotina genérica de mapa só atende **acesso
  dinâmico** (endereço calculado): 137 nós de 4.180, incluindo o driver
  de som, que escreve na APU indexado (`STA $4000,X`) — declarado, não
  escondido. Atalhos inline RAM/SRAM/ROM cobrem a maioria dos acessos
  dinâmicos sem chamar a rotina genérica.
- **Fronteira de NMI só onde pode travar**: cabeças de laço (alvo de
  aresta para trás; 164 no Antarctic), JSR, RTS e JMP indireto. Desvio
  condicional comum não paga a checagem; laço de espera (flag do NMI,
  sprite 0) tem aresta para trás e continua entregando o NMI.
- Materialização reaproveitada da 0.5.5 de propósito (apresentação,
  faixa Window comprimida do HUD/logo, corte de sprites 64→40, paletas
  RGB555, tiles, OAM, som APU→CH1/CH2/CH3 wave/CH4, montador, layout
  de bancos MBC5): o que muda é de onde vem o código do jogo.
- CLI: `nes2gbc construir <rom.nes> <saida.gbc> --semantica
  [--sobrescrever]` roda o oráculo (roteiro de 1.800 quadros), eleva
  guiado pelo trace, rebaixa e imprime o relatório com o custo
  estimado.

Código gerado: **64.002 bytes em 5 bancos** (0.5.5: 76.822 bytes em 11
bancos), para os mesmos 4.180 nós/1.401 blocos.

## Custo estimado × orçamento × medido

Estimativa da máquina do GBC sobre o roteiro de 1.800 quadros do
oráculo (título, Start, partida):

```
custo estimado por quadro de logica: codigo 242533 T + apresentacao
35256 T = 277789 T contra orcamento de 139600 T (velocidade dupla);
ESTOURA por 138189 T -> ~30.2 quadros de logica/s estimados
efeitos que nao cabem como estao (3): DMA de OAM em $F2F6/$F75C/$F7F8
(64 sprites > 40: corte obrigatorio)
reescritas propostas: corte_sprites x3, fundir_escritas x4,
laco_copia_para_bloco x6
```

Medição no PyBoy modo CGB, mesmo método nas duas ROMs (contador de
quadros de lógica do runtime em $C81A; título em janela de 300 quadros
GBC após estabilizar; partida = tempo para executar **600 quadros de
lógica** desde o Start, mesma carga de trabalho nas duas):

| | título | partida (600 quadros de lógica) |
|---|---:|---:|
| 0.5.5 (opcode a opcode) | 57,94/s | 1.109 quadros GBC → **32,31/s** |
| etapa 3 (IR rebaixada) | 58,13/s | 798 quadros GBC → **44,91/s** |

Partida **+39%** na mesma carga; título igual (limitado pelo VBlank).
Os ~33–36/s relatados na 0.5.5 eram janelas de cena; o método de carga
fixa acima é o comparável e foi aplicado igual às duas.

Estimado × medido: a estimativa (277.789 T/quadro médio do roteiro,
~30/s) é **conservadora**: superestima o medido (partida ~186.800
T/quadro de lógica a 44,91/s; título ~144.300 T/quadro, limitado pelo
VBlank). Causas declaradas: custo por nó é caminho típico sem os
atalhos mais baratos, a apresentação estimada é o caminho completo
(tudo sujo) e nem todo quadro paga a janela inteira, e o roteiro
mistura título e partida. O modelo acerta a conclusão que importa —
**estoura o orçamento de 139.600 T** — mas não é preditivo fino;
calibrar os componentes contra perfil medido é trabalho da etapa 6.

## Validação (PyBoy, modo CGB)

- **Título reconhecível**: logo "Antarctic Adventure" inteiro na faixa
  Window comprimida, PLAY SELECT/LEVEL 1-3 legíveis (captura
  `titulo.png`).
- **Start inicia a partida**: mapa ANTARCTICA e depois a pista com HUD
  `1P/HI/STAGE-01`, `TIME/REST/SPEED` presente e atualizando
  (TIME 0066→0062→0036, REST caindo nas capturas).
- **Direcional responde**: direita move o pinguim para a borda direita
  (`partida-direita.png`); esquerda idem no roteiro de validação.
- **Som tocando**: captura de áudio da partida, 482.190 amostras
  estéreo a 48 kHz, 240.822 não-zero (`audio-partida.wav`, canal 0).
- **Soak sem congelar**: 36.000 quadros GBC (~10 min emulados) com
  direcional variando: lógica avançou 21.314 quadros, armadilha do
  despachante zerada.

## Diferencial contra o oráculo (declarado, não escondido)

RAM do NES ($C000–$C7FF no GBC) comparada com a RAM do oráculo no
mesmo número de quadros de lógica, só-título (sem entrada) e com o
roteiro de botões do oráculo aplicado por quadro de lógica:

| roteiro | quadro | RAM etapa 3 × oráculo | RAM etapa 3 × 0.5.5 | OAM sombra × 0.5.5 | paleta × 0.5.5 |
|---|---:|---:|---:|---:|---:|
| só-título | 300 | 8/2.048 bytes | 2 | 0 | 0 |
| só-título | 600 | 8/2.048 bytes | 2 | 0 | 0 |
| só-título | 900 | 126/2.048 bytes | 73 | 40 | 0 |
| com Start/direcional | 300 | 8/2.048 bytes | 2 | 0 | 0 |
| com Start/direcional | 600 | 320/2.048 bytes | 52 | 0 | 0 |
| com Start/direcional | 900 | 153/2.048 bytes | 85 | 8 | 0 |

Leitura honesta: nos quadros 300/600 do título a divergência contra o
oráculo é de 8 bytes (contadores/fase e área de pilha $01EC–$01F1) e a
etapa 3 está a 2 bytes da 0.5.5, com OAM/paleta idênticas — o
rebaixador preserva o comportamento da materialização. Depois (attract
mode no título, partida com entrada amostrada por VBlank contra
quadro de lógica do oráculo, velocidade de lógica diferente da do NES)
a fase diverge e a comparação byte a byte deixa de ser o critério; é a
mesma classe de divergência já declarada nas etapas 1–2 contra o
FCEUX. O diferencial forte continua sendo IR × oráculo (1.800 quadros,
0 divergências, etapas 1–2); o de ponta a ponta quadro a quadro é a
etapa 4 do plano.

## Testes

- `cargo test --workspace --release`: **108/108** (101 anteriores + 5
  da máquina do GBC + 2 de integração do caminho semântico em
  `crates/gerar/tests/semantica.rs`: flags preguiçosas/shims/JSR e
  espera de VBlank/contador, ROM sintético → elevar → rebaixar →
  simular SM83).
- Warnings: os mesmos pré-existentes (20 em `gerar`, 2 no exemplo
  `tracar` do `sm83`); nenhum novo.

## Limites honestos

- **Não é 100% nem 60/s**: partida a ~45 quadros de lógica/s medidos;
  notas do som ainda podem esticar; apresentação continua a da 0.5.5
  (HUD/logo comprimidos 256→160, corte lateral da pista).
- Só mapper 0; salto indireto não elevado cai no despachante e para de
  forma visível (3 não resolvidos estaticamente, 2 resolvidos pelo
  trace do roteiro; código fora do roteiro continua risco declarado).
- Driver de som escreve na APU por endereço indexado: vai pela rede
  genérica (137 nós dinâmicos no total), não por shim específico.
- Joypad porta 1 sem shift register (lê $40 constante); leitura de
  registrador só-escrita devolve 0 (oráculo: barramento aberto) —
  igual à 0.5.5, declarado.
- Fusões propostas e não aplicadas: par de latch $2005/$2006 (falta
  prova de w=0 dominante) e laço de cópia desenrolado.
- Modelo de custo conservador (+~50% sobre o medido); sprite 0,
  envelope/length e temporização fina seguem aproximados como na
  0.5.5; sem teste em SameBoy/hardware real nem GUI compilada no
  Windows nesta etapa.
- O manipulador de NMI precisa terminar em RTI (a fila de catch-up e o
  estado de flags na fronteira assumem isso, como o runtime da 0.5.5).

## Próxima etapa do plano

Etapa 4: diferencial de ponta a ponta oráculo × IR × PyBoy quadro a
quadro com entradas reproduzidas e cobertura declarada; etapa 6:
otimização guiada pelo orçamento (fusão com prova, laço desenrolado,
calibração do modelo de custo contra perfil medido) antes de qualquer
meta de 60/s.
