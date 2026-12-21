# Etapa 12 — legibilidade e redimensionamento automático

A etapa 12 troca a compressão 256→160 da faixa de HUD/logo por
**refluxo de campos indivisíveis**: a apresentação é detectada no PC
a partir de amostras do oráculo (estabilidade em espaço de tela,
contraste de rolagem, campos que mudam no lugar, forma do glifo,
fonte ASCII/consecutiva, hit de sprite 0 e escritas de rolagem),
classificada em **provado / provável / recusado** e reconstruída na
Window do GBC com tiles íntegros 8×8, respiro entre campos e ordem
de leitura preservada. Automático sem prova cai para a faixa
comprimida declarando; modo exigido sem prova recusa com motivo.
O relatório de conversão declara detecção, campos, destinos,
diferencial de apresentação e origem de cada decisão.

No Antarctic Adventure: `1P-000000` e `HI-000000` separados, zeros
contáveis, `STAGE-01`/`TIME` legíveis, `REST` completo com `km`
restaurado por sprite reposicionado (a cor exata não existia em
nenhuma paleta de BG), `SPEED` completo com barras separadas e
contagem igual à do oráculo, título `Antarctic`/`Adventure` em duas
linhas sem fusão e menu inteiro. `SOUTHPOLE` do mapa segue pequeno
no LCD: já era tile íntegro, transplante igual não enlarguece —
limite declarado, não defeito escondido.

## Números medidos

- Partida: **60,84 quadros de lógica/s** (600 quadros de lógica em
  589 quadros GBC, PyBoy CGB, mesmo método da etapa 11; etapa 11:
  587 = 61,05/s). Acima da meta de 60,1/s, sem regredir além do
  ruído de poucos quadros.
- `apresentacao.hud = faixa-comprimida` no Antarctic reproduz a ROM
  da etapa 11 **byte-idêntica** (SHA-256
  `a1c9d2702523ca71f973c2092169d4a17f7646161be0fbd03698f6e85e9acbcd`).
- Detecção no Antarctic: HUD provado (linhas 3–4, cobertura 100%),
  logo provado (linhas 10–11, cobertura 100%); diferencial de
  apresentação campo a campo com 0 divergências nas amostras.
- Sintéticas UxROM (CHR RAM, troca PRG) e CNROM (fonte por banco
  CHR) com HUD/contador próprio: HUD provado e diferencial de
  apresentação 0 nas duas — genericidade fora do Antarctic.
- Contador sem adiamento sob backlog: caminho direto copia só os
  campos da linha do contador para o mapa destino; meta de
  atualização em até 2 VBlanks.

## Buracos e progressão

Os buracos da pista são tiles de fundo azuis no oráculo e aparecem
no emulador; o relato de hardware (não aparecem / fase não
continua) é tratado como defeito nomeado: com HUD legível, contador
sem adiamento e janela sem adiamento por orçamento da faixa, o
reteste no CGB-001 precisa confirmar buraco visível com
antecedência, completar a fase 1 e ver a fase 2 começar. No
oráculo, completar REST=0 leva a mapa e STAGE-02; o diferencial
lógico longo não completa a fase, então a transição não estava
provada por ele. **Não é 100% sem o hardware confirmar.**

## Rede neural

Classificador de padrões (HUD/contador, logo, buraco/obstáculo,
transição de fase, split, som/latência, negativo) treinado em
corpus gerado no PC, held-out por família de variação: precisão
**100,0%** em 980 exemplos held-out contra **98,0%** da regra
determinística (3.920 de treino, 60 épocas). Ganho de
velocidade/tempo de conversão medido: **zero** — a rede só
classifica/ordena no PC, a ROM não muda por ela e o treino custa
tempo. Defeitos reais localizados/corrigidos pela rede nesta etapa:
**0**; HUD, buracos e progressão foram achados por vídeo/oráculo e
provados por diferencial. Regra dura mantida: rede propõe, prova
diferencial dispõe. Desligada por padrão
(`desempenho.rede_neural = nao`).

## GUI

Refinamento Qt sem perder leveza: grupo de opções de apresentação
(HUD automático/refluxo/comprimida/desligado montando `--ajuste`),
barra de progresso indeterminada durante o núcleo, resumo legível
da conversão (perfil, decisões, limites, quadros/s do relatório),
ícone/identidade desenhado no código, atalhos (Ctrl+O, F5,
Ctrl+Enter, Ctrl+S), foco/ordem de tabulação/nomes acessíveis e
tema seguindo o sistema (paleta Qt). Textos pt/en/es conferidos
programaticamente por `ferramentas/conferir-textos-gui.py`
(83/83 campos nos três idiomas). Compilação no Windows de Gabriel
(Qt 6.12.1 MinGW, GUI fechada) segue como confirmação pendente.

## Limites honestos

HUD de base, texto de tela cheia, placar só em sprites, fonte
compacta/própria e MMC1 gerando `.gbc` continuam sem materialização
(recusam ou caem declarando, conforme o modo). Uma Window só.
SameBoy/BGB e o CGB-001 real são a prova final pendente.
