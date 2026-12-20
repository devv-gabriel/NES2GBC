# FAQ e limitações

## O que o nes2gbc gera: emulador ou port?

Port. As máquinas semânticas rodam no PC, em tempo de compilação, e
a ROM `.gbc` gerada é código SM83 nativo. Um emulador fiel dentro do
GBC foi medido e descartado: 15,5% da CPU do NES, faltam 6,4× (ver
[`desempenho.md`](desempenho.md)).

## Quais jogos convertem hoje?

Jogos **mapper 0 (NROM)**, PRG de 16 ou 32 KiB — o território do
Antarctic Adventure e dos jogos simples da primeira geração. Cada
jogo sai com cobertura declarada em número e validação contra a
máquina fiel; cobertura baixa aparece como risco no comando
`analisar`, antes de gerar ROM.

## E MMC1/MMC3, os jogos famosos?

Não funcionam hoje. O caminho declarado: a máquina do NES aprende
cada mapper (banco de programa/gráfico, IRQ de varredura no MMC3) e
a do GBC responde com o MBC5. É etapa futura, não suporte existente
— qualquer lista maior que "mapper 0" está errada.

## Por que a tela não é igual à do NES?

Geometria: 256×240 não cabe em 160×144 sem perder algo. A política
atual recorta a cena, comprime a faixa de HUD/logo descartando
colunas vazias e recompõe o título; perdas declaradas incluem céu
cortado, laterais cortadas, logo sem espaço entre palavras e
sprites 64→40. As opções (corte, squash, janela mais alta, câmera)
são escolha de quem joga, com capturas comparativas — ver
[`apresentacao-grafica.md`](apresentacao-grafica.md).

## Por que a fluidez ainda é estranha?

A lógica roda a ~49 quadros/s contra a tela a 59,7/s: ~27% das
telas repetem o quadro anterior, em padrão irregular. A meta é os
60,1/s do NES; o som já foi desacoplado desse relógio e anda a ~99%
do andamento original, mas a lógica ainda não chegou lá.

## O som é igual ao do NES?

Convertido canal a canal (pulsos→CH1/CH2, triângulo→wave CH3,
ruído→CH4) com frequência exata e andamento a ~99%. Envelope/length
são aproximações; sem DMC e sem sweep — o jogo de referência não
usa, outros podem precisar. Ver [`som.md`](som.md).

## Funciona em hardware real?

Provado no GBC kiwi CGB-001 de Gabriel com flashcart GB Pro+ REV.H:
boot, título, menu, mapa, partida e som no andamento, com vídeo do
aparelho. O mesmo vídeo pegou HUD ausente e título degradado fora
do emulador; a correção (etapa 6) aguarda reteste no hardware.
SameBoy ainda não foi testado. Não atualize o firmware do GB Pro+:
nesse modelo ele é congelado e atualizar pode matar o cartucho.

## Preciso do ROM original?

Sim — o projeto não inclui ROM de jogo nenhum, e os pacotes de
código-fonte são auditados para não conter ROM. Para exercitar a
ferramenta sem jogo, `nes2gbc gerar-rom-teste teste.nes` gera uma
ROM sintética.

## O que acontece com código que a descoberta não alcança?

Salto indireto resolvido pelo trace do oráculo entra na IR; o que
não foi descoberto nem executado no roteiro para na **armadilha
visível** do despachante — nunca executa lixo em silêncio. A
cobertura e os saltos não resolvidos são declarados em número no
relatório de análise.

## Precisão de ciclos?

Não há. Temporização é por quadro/efeito, sprite 0 é aproximado,
interrupções entre instruções. Efeitos de meio de quadro (splits)
são tratados como política de apresentação do alvo, não como
reprodução ciclo a ciclo do NES.

## Limites resumidos

- Só mapper 0; sem MMC1/MMC3/UxROM.
- Partida ~49/s (meta 60,1/s), telas repetidas, fluidez irregular.
- Perdas geométricas declaradas; sprites 64→40, 10/linha.
- Som sem DMC/sweep; envelope/length aproximados.
- HUD/título da etapa 6 não provados ainda no hardware; SameBoy não
  testado.
- Nenhuma versão é declarada 100% funcional.
