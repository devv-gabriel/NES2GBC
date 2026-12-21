# Etapa 11 — perfeição do Antarctic: 60/s na partida e soak corrigido

Gabriel testou a etapa 10 e relatou regressão: problemas gráficos,
som lento e falhado, lentidão e demora nas respostas dos controles.
Definiu que só queria retorno com a ROM funcional pronta. Esta etapa
trabalhou até fechar os quatro sintomas medidos no emulador e o
defeito de soak. **Não é 100%**: o reteste no CGB-001 dele e o
SameBoy/BGB continuam sendo a prova que falta, e a compressão da
faixa (logo sem espaço, REST/SPEED apertados) continua declarada.

## Sintoma a sintoma (PyBoy CGB, método reproduzível)

Método: título até 360 quadros de lógica, Start por 10, partida de
600 quadros de lógica; contador de lógica do runtime.

| Sintoma | Etapa 10 | Etapa 11 |
|---|---|---|
| Gráfico | 21,3% telas repetidas | **4,6% repetidas**; título idêntico ao da etapa 10 na captura |
| Som lento/falhado | RMS −24,36 dBFS; maior silêncio 2.740 ms | RMS **−24,07 dBFS**; maior silêncio 2.820 ms começando aos 4,84 s (mesma pausa de mapa/contagem da etapa 10: 4,86 s); ataques iniciais idênticos (850/1.690/2.190/3.530 ms) |
| Lentidão | partida 737 quadros GBC = 48,62/s; título total 440 | partida **587 = 61,05/s**; título total 444 |
| Controle demorado | medianas RAM 9, tela 1, OAM 12 quadros GBC | medianas RAM **5**, tela 1, OAM **6** quadros GBC (mesmo método nas duas) |

Distribuição da partida: etapa 10 {0: 157, 1: 569, 2: 3, 3: 7,
4: 1} → etapa 11 {0: 27, 1: 522, 2: 36, 3: 1, 4: 1}. A fase cara
sustentada (quadros 455+ da carga) caiu para **130.204 T/quadro de
lógica**, abaixo do orçamento de 139.600 T; trabalho médio da carga
inteira: 70.162 T/quadro. Restam 50 quadros caros (transições,
média 216.496 T), absorvidos pela fila sem backlog sustentado.

## Soak: a ROM parava e não recuperava — corrigido

36.000 quadros GBC sem entrada: a lógica avançava 14.031 e parava
sem recuperar com Start (etapas 9 e 10). Causa: truque legítimo do
jogo no manipulador de NMI (`PLA; PLA; RTS` descartando um retorno)
deixava um quadro nativo órfão por quadro; em ~17 quadros o SP
invadia a HRAM e matava as interrupções. Correção em duas camadas:
snapshot de profundidade/SP nas fronteiras limpas (NMI e tick de
áudio) restaurado no RTI/fim do tick, e o RTS geral descartando
quadros nativos até o retorno emulado conferir com um ancestral.
Teste sintético de regressão cobre `PLA/PLA/RTS` e `TXS` no NMI.

Prova na ROM final (PyBoy, 36.000 quadros GBC): com Start no início,
lógica avança **37.054** quadros, última mudança no quadro 35.999 e
Start depois continua (+1.248 em 1.200 quadros); sem entrada desde
o boot, avança **37.116**, última mudança em 35.999 e Start inicia
partida nova (+1.220).

## O que mudou

- **Espera de sprite 0 por equivalência**: os laços `LDA $2002;
  AND #$40; BNE/BEQ` viram uma leitura real do shim com o estado de
  saída exato — a Window/STAT já faz o split nativamente, esperar a
  fase era pacing redundante que custava um quadro inteiro.
- **Folha inline e JSR/RTS simples provados**: sub-rotina folha
  (sem efeitos) entra inline no chamador; sub-rotina exclusiva sem
  truque de pilha (profundidade PHA/PLA provada) usa quadro nativo
  enxuto com sentinela, sem profundidade/banco/checks do caminho
  geral.
- **Fusões de laços quentes multi-bloco** com guarda em tempo de
  execução e laço original como reserva: cópia ROM→RAM via folha
  ($C474/$C482), metasprite ($E549), preencher indireto com passo
  ($E630) e cópia indireta de 4 bytes com ADC nas pontas ($E5AB).
  Equivalência provada caso a caso contra a ROM sem fusões:
  **164/164 estados finais exatos** (A/X/Y/P, S, SP, banco WRAM e
  os 2 KiB de RAM), incluindo guardas que falham.
- **Marcas finas de apresentação**: lote de VRAM só suja
  atributo/faixa se o intervalo toca a área; `FAIXA_CONTEUDO_SUJO`
  vira máscara por linha; opaco só nos grupos renderizados (força
  linha inteira em paleta/atributo/layout); escrita em $2007 só
  classifica faixa/atributo quando o byte da sombra muda.
- **OAM incremental exato**: DMA compara a fonte byte a byte com a
  sombra (assinatura de modo HUD/faixa/ctrl); idêntico pula cópia,
  conversão e sujeira de vídeo. Sem hash — comparação exata.
- **Faixa adiada sob backlog**: com NMI na fila e HUD já
  apresentado, o render da faixa espera a próxima apresentação sem
  backlog e renderiza só o conteúdo mais novo uma vez. Na transição
  do HUD nunca adia. Preço declarado: placar/tempo podem atrasar
  alguns quadros sob carga; a faixa antiga continua na Window.
- **Micros medidos**: endereço indireto-Y com `[HL+]`, leitura
  dinâmica testando ROM primeiro, incremento de endereço VRAM e bit
  sujo na memória, `chamar_simples` com destino na pilha e di/ei
  (o rascunho único era atravessável por VBlank — defeito latente
  corrigido), tabelas pequenas realocadas e atributo de sprite
  calculado para caber no banco 0.
- **Rede neural local**: continua desligada por padrão; ganho zero
  medido na etapa 10 e nenhuma medição nova justificou religar. A
  porta de prova determinística segue obrigatória.

## Validação

- Suíte: **126/126** (`cargo test --release --workspace`).
- Diferencial longo IR × oráculo: 32.400 quadros, 0 divergências.
- Equivalência das fusões: 164/164 casos exatos.
- Soak com e sem entrada: acima, com retorno e partida nova.
- Capturas título/mapa/partida com HUD no pacote da etapa.
- Áudio capturado (`partida.wav` no pacote): andamento do tick
  desacoplado mantido; a pausa longa é a do mapa/contagem, igual à
  etapa 10.
- SameBoy/BGB indisponíveis no ambiente; hardware pendente.

## Limites que continuam

- Não é 100%: título/menu e HUD seguem com a compressão 28→20
  (logo sem espaço entre as palavras, REST/SPEED apertados) —
  legibilidade é o próximo item do roteiro do ápice.
- Etapas 6–11 ainda não provadas no CGB-001; o emulador já escondeu
  defeito antes (HUD ausente na etapa 5), então hardware decide.
- Mappers como na etapa 8: 0, 2 e 3 gerando `.gbc` (2 e 3 só com
  sintéticas); MMC1 sem `.gbc`; sem MMC3.
- Sem precisão de ciclos do NES; sprite 0 aproximado; som sem DMC
  e sem sweep.
