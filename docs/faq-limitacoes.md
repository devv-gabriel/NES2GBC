# FAQ e limitações

## O que o nes2gbc gera: emulador ou port?

Port. As máquinas semânticas rodam no PC, em tempo de compilação, e
a ROM `.gbc` gerada é código SM83 nativo. Um emulador fiel dentro do
GBC foi medido e descartado: 15,5% da CPU do NES, faltam 6,4× (ver
[`desempenho.md`](desempenho.md)).

## Quais jogos convertem hoje?

Pelo caminho semântico: **mapper 0 (NROM)**, PRG de 16 ou 32 KiB;
**mapper 2 (UxROM)**, PRG de 32–256 KiB com CHR RAM; e **mapper 3
(CNROM)**, PRG de 16/32 KiB com CHR ROM de 16–64 KiB. UxROM/CNROM
foram provados com ROMs sintéticas próprias (diferencial oráculo ×
IR, ROM gerada no PyBoy, soak) — nenhum jogo comercial desses
mappers foi convertido ainda, e jogo real pode exercitar caminhos
que a sintética não exercita. Cada jogo sai com cobertura declarada
em número; cobertura baixa aparece como risco no `analisar`.

## E MMC1/MMC3, os jogos famosos?

MMC1 (mapper 1) está **parcial**: oráculo com registrador serial,
modos PRG/CHR e espelhamento dinâmico, descoberta e IR provados por
diferencial com ROM sintética — mas a ROM `.gbc` do MMC1 ainda não
é gerada, e o pedido é recusado com erro claro. MMC3 (IRQ de
varredura) não começou. Qualquer lista maior que "0, 2 e 3 gerando;
1 em oráculo/IR" está errada. Ver
[`maquina-semantica-etapa-8.md`](maquina-semantica-etapa-8.md).

## Por que a tela não é igual à do NES?

Geometria: 256×240 não cabe em 160×144 sem perder algo. A política
atual recorta a cena, comprime a faixa de HUD/logo descartando
colunas vazias e recompõe o título; perdas declaradas incluem céu
cortado, laterais cortadas, logo sem espaço entre palavras e
sprites 64→40. As opções (corte, squash, janela mais alta, câmera)
são escolha de quem joga, com capturas comparativas — ver
[`apresentacao-grafica.md`](apresentacao-grafica.md).

## A fluidez fechou?

Na carga medida do Antarctic Adventure, sim: a lógica roda a
**60,43 quadros/s** pelo método reproduzível (etapa 15; 600
quadros de lógica em 593 quadros GBC), acima dos 60,1/s do NES
nessa carga. Histórico rotulado: 48,62/s na etapa 10, 61,05/s na
11, 60,84/s na 12, 60,95/s nas 13–14. Isso não é precisão de
ciclos do NES: temporização é por quadro/efeito, sprite 0 é
aproximado e sob backlog o HUD pode atrasar alguns quadros. O som
é desacoplado desse relógio e anda a ~99% do andamento original.

## E a rede neural, ela decide a conversão?

Não. A rede propõe, a prova determinística dispõe: 13 frentes
desligadas por padrão, nenhuma muda a ROM sem porta de prova.
Classificar não é materializar (frentes novas são triagem), o
corpus sintético não transfere para ROM real no
leave-one-ROM-out e `rotinas` em trace real é fraco. O autotreino
por ROM e o relato de problema são locais, junto do perfil. Ver
[`rede-neural-curriculo.md`](rede-neural-curriculo.md).

## O som é igual ao do NES?

Convertido canal a canal (pulsos→CH1/CH2, triângulo→wave CH3,
ruído→CH4) com frequência exata e andamento a ~99%. Envelope/length
são aproximações; sem DMC e sem sweep — o jogo de referência não
usa, outros podem precisar. Ver [`som.md`](som.md).

## Funciona em hardware real?

Provado no GBC kiwi CGB-001 de Gabriel com flashcart GB Pro+ REV.H:
boot, título, menu, mapa, partida e som no andamento, com vídeo do
aparelho. Vídeos posteriores pegaram HUD/placar, cores incorretas e
problemas de mapa fora do emulador; as correções das etapas 12–15
aguardam reteste no hardware — cor exata, buracos da pista e
progressão de fase só o aparelho confirma. SameBoy/BGB ainda não
foram testados. Não atualize o firmware do GB Pro+:
nesse modelo ele é congelado e atualizar pode matar o cartucho.

## Preciso do ROM original?

Sim — o projeto não inclui ROM de jogo nenhum, e os pacotes de
código-fonte são auditados para não conter ROM. Para exercitar a
ferramenta sem jogo, `nes2gbc gerar-rom-teste teste.nes` gera uma
ROM sintética (há variantes `-uxrom`, `-cnrom` e `-mmc1`).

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

- Gerando `.gbc`: mapper 0, 2/UxROM (só CHR RAM) e 3/CNROM,
  provados com sintéticas; MMC1 só oráculo/IR; sem MMC3.
- Partida do Antarctic 60,43/s pelo método reproduzível (etapa
  15), acima dos 60,1/s do NES nesta carga; sem precisão de ciclos.
- Perdas geométricas declaradas; sprites 64→40, 10/linha.
- Som sem DMC/sweep; envelope/length aproximados.
- HUD/título/cor/mapa corrigidos no emulador, aguardando reteste
  no CGB-001; buracos/progressão pendentes; SameBoy/BGB não
  disponíveis neste ambiente.
- Rede neural: classificar ≠ materializar; sintético não transfere
  para ROM real; `rotinas` LORO fraco; tudo desligado por padrão e
  atrás de porta de prova.
- Nenhuma versão é declarada 100% funcional.
