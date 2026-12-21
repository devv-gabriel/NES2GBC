# Apresentação gráfica

O problema geométrico é insolúvel sem perda: NES desenha 256×240,
GBC mostra 160×144. Cortar, comprimir faixa, mover HUD para a
camada Window e seguir o personagem com câmera são ports diferentes,
com perdas diferentes. Este documento declara qual política está em
uso, o que ela perde e o que é defeito corrigível — as duas coisas
nunca se misturam.

## Conversão de formato (não de bytes)

- CHR planar do NES → tiles intercalados do GBC, duas pattern tables
  nos bancos de VRAM; escrita em CHR RAM suportada.
- Atributos grosseiros do NES (grade 32×32 px) expandidos para
  atributo por tile do GBC.
- Paletas NES → RGB555, com ordem de bytes conferida em quadro
  renderizado (canal trocado passa em teste unitário e só aparece
  no olho: já aconteceu, logo azul saindo vermelho na 0.5.0).
- OAM convertida com seleção: 64 sprites do NES → 40 do GBC,
  10 por linha; sprites inteiramente sob a faixa do HUD são
  descartados na seleção, liberando vagas. No jogo de referência o
  oráculo conta 43 visíveis na cena e máximo de 8–9 por linha —
  o limite por linha não é o gargalo, o total é.
- Truque de sprite 0 + reset de rolagem (HUD fixo do NES) vira
  estrutura do alvo: faixa na camada Window, sem depender de
  temporização de sprite.

## Política atual

- **Cena principal**: janela visível recortada da nametable
  sombreada, com rolagem copiada e split de rolagem no meio do
  quadro (HUD fixo + pista rolando), SCX/SCY limitados à folga da
  janela quando a faixa está ativa.
- **Faixa comprimida (HUD e logo)**: linhas de texto do topo
  (placar/HI/STAGE/TIME/REST/SPEED; logo e menu no título) vão para
  a camada Window, comprimidas de 28→20 colunas descartando colunas
  de tile vazias em vez de espremer 256→160 — foi o que tornou
  SPEED, km e os campos legíveis e separados. Preço declarado:
  logo sem espaço entre as palavras, REST/SPEED apertados.
- **Título recomposto** (etapa 6): Konami® inteiro acima da faixa,
  faixa do logo em WY=16 com troca de pattern table por raster
  (STAT LY=16/40), copyright e menu (que são sprites) com
  deslocamento próprio, cursor alinhado ao nível selecionado.
- **Variante D** (janela da pista mais alta, mais céu, pinguim mais
  baixo) gerada como ROM separada para comparação no hardware,
  porque a escolha de política é de Gabriel. A ROM principal mantém
  a origem atual.

Perdas restantes, declaradas: céu da pista cortado (61→4 linhas na
cena medida), TIME OVER fora da janela na política principal,
laterais de título/mapa cortadas, sprites 64→40. Opções
comparativas com capturas (corte pelo topo, squash vertical, janela
mais alta, câmera seguindo o pinguim) foram preparadas na etapa 5
como simulação offline declarada, não ROM.

## ISR de VBlank e o prazo de 4.560 dots

A apresentação inteira precisa caber no VBlank. A ordem atual
(etapa 5 gráfica): OAM DMA → faixa (tiles + mapa/atributos) →
paletas só-sujas (sombra RGB555 pré-computada, máscara de slots) →
janela GDMA só se o buffer mudou e o LY permite → atributos da
janela. Trabalho que não cabe **rearma** para o VBlank seguinte em
vez de se perder; GDMA que cruzava para o modo 3 era a causa de
letras faltando e atributos velhos. A faixa só liga com transferência
garantida, com histerese de falha de 3 VBlanks e handshake para a ISR
não consumir pendência no meio da cópia do HUD.

## O que o hardware real ensinou

No emulador o HUD estava legível; no CGB-001 ele sumia e o título
degradava (vídeo de Gabriel, etapa 5). Causa raiz (etapa 6): a
expiração da histerese lia a variável errada
(`APRESENTAR_ORCAMENTO` em vez de `FAIXA_FALHA_DESDE`, escrita e
nunca lida) — a graça de 3 VBlanks não existia, e a fase do split no
hardware fazia a decisão falhar e matar a faixa sem recuperação.
Correção aplicada e validada no PyBoy (HUD presente, injeção de
falha não derruba o HUD de forma permanente); **a prova final é o
reteste no aparelho**. Lição permanente: apresentação aprovada só
no emulador não está aprovada.

Defeitos gráficos já corrigidos com contagem antes/depois: faixa
preta intermitente na pista (170/948 quadros → 0/952, etapa 4),
barra preta do mapa ANTARCTICA (48/207 → 3/183 → resíduo de
2 quadros, etapas 5–6), OAM truncada perdendo pinguim/foca,
"E" deformado no título por split em tela estática.

## Cor (etapa 13)

Gabriel relatou cores incorretas no CGB-001 na etapa 12. A tabela
antiga tinha matizes errados contra a referência NES clássica do
2C02 (azul $12 roxo, amarelo $38 esverdeado, $3D cinza em vez de
branco rosado, branco 29/31) e não compensava o LCD reflexivo, que
lava a cor. A política `apresentacao.paleta` decide: `viva-lcd`
(padrão) pré-compensa o LCD para o hardware real, `fiel` é o
RGB555 mais próximo da referência para monitor, `legada` é a
tabela antiga. Ênfase de cor e cinza do $2001, antes ignorados,
são genéricos no runtime. Detalhes, números e rede de cor em
[`maquina-semantica-etapa-13.md`](maquina-semantica-etapa-13.md).

## Etapa 15: cor e mapa

Defeito de atributo dependente de fase corrigido (atributo/paleta
sujos da troca de cena não são descartados; o mapa ANTARCTICA
recupera o continente laranja), cena estática sem faixa com corte
centrado (mapa centrado) e paleta `viva-lcd`/`fiel` refinada pelo
ótimo perceptual no PC (ΔE médio 9,94→8,69 nas 64 cores, contra a
referência declarada). Partida a 60,43/s no método reproduzível.
Cor exata só o CGB-001 confirma; laterais do mapa cortadas e
SOUTHPOLE pequeno seguem perdas declaradas; buracos da pista e
progressão de fase aguardam prova no hardware. Detalhes em
[`maquina-semantica-etapa-15.md`](maquina-semantica-etapa-15.md).
