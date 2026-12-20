# nes2gbc — etapa 6: correção pelo vídeo de hardware real

Base: etapa 5 integrada. Evidência nova: vídeo do Gabriel no GBC kiwi
CGB-001 + GB Pro+ REV.H (132,5 s), analisado quadro a quadro em
`analise-video.md` e `frames-anotados/` da entrega, com diagnóstico
de causa em `diagnostico-hud.md`. Não é 100%: só o próximo teste no
hardware prova HUD, título e menu no CGB-001 real.

## O que o hardware provou (etapa 5)

- A ROM grava na flash do GB Pro+ (erase/write ~14–22 s) e boota:
  logo Nintendo íntegro, título abre, menu navega (LEVEL 1↔2),
  seleção entra no jogo.
- Mapa ANTARCTICA sem a barra preta da etapa 4.
- Partida contínua por ~90 s sem congelar, pinguim/obstáculos/focas/
  água coerentes com o oráculo. A diagonal azul à esquerda e a faixa
  de água na base não são defeitos: conferem com oráculo e PyBoy.
- Música com andamento estável, loop de 25,7 s igual ao PyBoy
  (~99% do original); a desaceleração da etapa 4 não voltou.
  Na gravação ela vem em frases com buracos de 3–8 s — canal fraco
  no hardware ou gate/supressão do celular, indistinguível pelo
  vídeo. Fluidez fina e flicker a 60 Hz não são mensuráveis num
  vídeo comprimido a 29,75 fps.

## Defeitos provados pelo vídeo

1. **HUD da partida ausente** — placar/HI/STAGE/TIME/REST/SPEED não
   aparecem em nenhum dos ~90 s, embora legíveis no PyBoy. É o
   "sem marcar pontos": sem HUD, o placar é invisível.
2. **Título pior que no PyBoy** — Konami® só como fragmento "Kon"
   rolando na transição e ausente no título estável; LEVEL 1
   piscando/sumindo; cursor fraco; logo deslocando na saída.

## Causas e correções

### HUD

- Bug certo de código: a expiração da histerese na ISR de VBlank lia
  `APRESENTAR_ORCAMENTO` (rascunho com valores 0/1/3) em vez de
  `FAIXA_FALHA_DESDE`, que era escrito e nunca lido. A graça de
  3 VBlanks não existia: a primeira decisão que falhasse matava a
  faixa no VBlank seguinte. No PyBoy a amostragem da decisão sempre
  acertava a fase do HUD; no hardware a fase do split desloca, a
  decisão falha e o HUD morre sem se recuperar. O título, sem split,
  funcionava — por isso o logo aparecia e o placar não.
- Correção: ler `FAIXA_FALHA_DESDE`; remover o portão de
  máscara/rolagem da decisão (a assinatura de conteúdo das linhas
  já é específica e não muda com a fase do split); retrava na mesma
  linha não zera mais `FAIXA_TRANSFERIDA`; troca de sabor reescreve
  o mapa da Window.

### Título completo em 144 px

Recomposição semântica da cena, não corte:

- BG com origem Y=4 mostra o **Konami®** inteiro acima da faixa.
- Faixa do logo desce para **WY=16**; STAT em LY=16 põe tiles com
  sinal (bit4=0) só durante a faixa e reagenda o corte para LY=40,
  onde restaura bit4=1 e aplica **SCY=40**, subindo copyright e
  menu. `aplicar_video` respeita WY/SCY por fase (LY), sem desfazer
  a ISR no meio do quadro.
- Sprites do título (copyright e menu são sprites) com faixa de Y e
  deslocamento próprios: cursor alinhado ao LEVEL selecionado,
  LEVEL 1/2/3 inteiros, © 1985 KONAMI legível.
- Tentativa descartada com medição: tiles da faixa em $8800
  (índices 128–187) apagavam a CHR da pista no banco 0 e a partida
  virava padrão azul. A faixa ficou em $9000 nos dois sabores; quem
  alterna é o bit4 por raster.

### Política B + D

- B (corte pelo topo no título/mapa) foi superada pela recomposição
  acima: Konami®, logo, copyright e menu cabem sem cortar o topo.
- D média (janela da pista mais alta) vai como **ROM variante**
  `ANTARCTIC-D.GBC` para comparação no hardware, porque o Gabriel
  ainda não escolheu: origem Y=8 na partida, mais céu visível, ao
  preço do pinguim mais baixo e cortado na base na captura do PyBoy.
  A ROM principal mantém Y=10.

## Validação (PyBoy CGB, mesma carga fixa da etapa 5)

- Suíte: **109/109** testes.
- Título: 55,94/s (etapa 5: 56,14/s); partida: 600 quadros de
  lógica em 726 quadros GBC = **49,36/s** (etapa 5: 728 = 49,23/s).
  Variante D: 725 = 49,43/s.
- Título estável em capturas repetidas (Konami®, logo inteiro,
  © 1985 KONAMI, PLAY SELECT, LEVEL 1/2/3, cursor alinhado;
  Select alterna o nível). Mapa sem resíduo de faixa. Partida com
  HUD presente e transferido, `FAIXA_FALHANDO=0` nas amostras;
  injeção de falha forçada não derruba o HUD de forma permanente.
- Soak de 36.000 quadros GBC sem congelar (lógica avançou 23.635).
- Áudio capturado na partida tocando (RMS 7,34 contra 7,28 da
  etapa 5, mesma captura); andamento já provado no hardware pelo
  loop de 25,7 s do vídeo.
- ROMs de 512 KiB, GBC-only ($C0), MBC5+RAM ($1A), checksums de
  cabeçalho $22 e globais conferidos byte a byte.

## Limites honestos

- Não declarar 100% antes do próximo vídeo/teste no CGB-001: HUD
  persistente sob a fase real de IRQ/GDMA, título/menu legíveis no
  LCD real, placar marcando, som contínuo no alto-falante e fluidez
  só o hardware prova.
- Partida abaixo dos 60/s do NES (~49/s no PyBoy), telas repetidas,
  compressão 28→20 deformando logo/HUD (logo sem espaço entre as
  palavras), sprites 64→40, corte lateral/vertical, mapper 0 apenas,
  sem SameBoy, GUI da etapa 6 não compilada no Windows do Gabriel.
- REST/SPEED continuam apertados pela compressão; legibilidade fina
  no LCD real é parte do próximo teste.

## Roteiro curto de reteste no GB Pro+

1. Copiar `ANTARCTIC.GBC` (e, se quiser comparar, `ANTARCTIC-D.GBC`)
   para a raiz do microSD. Não atualizar o firmware do GB Pro+.
2. Boot: conferir Konami®, logo, © 1985 KONAMI, PLAY SELECT e
   cursor nos três níveis.
3. Partida: conferir placar/HI/STAGE/TIME/REST/SPEED o tempo todo e
   se os pontos marcam; som contínuo ou em frases; fluidez.
4. Se congelar, anotar o momento/cena. Vídeo do título e de ~1 min
   de partida basta para fechar a etapa.
