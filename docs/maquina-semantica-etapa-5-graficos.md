# Máquina semântica — etapa 5 gráfica (integrada com som)

Rodada gráfica sobre a etapa 4, integrada com a etapa 5 de som
(tick de áudio desacoplado, teto da fila de NMI 32, fronteira de
um byte, barra do mapa — ver `maquina-semantica-etapa-5.md`).
**Não é 100% nem 60/s**; números e limites no relatório da
entrega (`relatorio-etapa-5.md` no pacote).

## Apresentação (ISR de VBlank)

Ordem nova, pensada para o prazo de 4560 dots do VBlank:
OAM DMA → faixa (tiles + mapa/atributos) → paletas só-sujas →
janela GDMA só se o buffer mudou → atributos da janela.
Trabalho adiado (orçamento: atributos da janela com faixa de
2+ linhas ou faixa+paleta; janela com faixa de 2+ linhas e
paleta) rearma a apresentação para o VBlank seguinte em vez de
se perder. GDMA da janela só começa se o LY ainda permite caber
no VBlank; o laço de paletas para se o LY sair do VBlank e a
máscara restante rearma. Paletas usam sombra RGB555
pré-computada na escrita de `$3Fxx` e máscara de 32 slots
(byte zerado pula 8 slots) — varrer 32 slots empurrava o GDMA
seguinte para o modo 3, onde a transferência se perdia
(atributos da faixa stale, letras da janela faltando).

## Faixa comprimida

- Window só liga com faixa já transferida ou transferência
  garantida na mesma ISR; histerese de falha expira em 3
  VBlanks na ISR; retravar quando física/padrão/origem mudam,
  mesmo na mesma linha; render desligado sustentado desativa.
- Handshake `FAIXA_PREPARANDO`: a ISR não consome pendência no
  meio de `copiar_hud`; bit5 de apresentação é derivado no fim
  de `aplicar_video` a partir de `FAIXA_PENDENTE`.
- LCDC: bits 0/4/5 pertencem a VBlank/STAT; RMW com `di`/`ei`.
  Durante a faixa, LCDC bit0=0 dá prioridade mestra do BG
  sobre sprites; STAT LY24 restaura e aplica o split agendado.
- Split com faixa: base zero, rolagem fina da pista agendada
  para o STAT LY24 (aplicada na hora se o LY já passou).
  Sem faixa: SCX sem limite (split legítimo passa da folga),
  SCY com clamp com sinal 0–8; guarda de máscara da etapa 5
  (BG desligado = endereçamento, não split) mantida.
- Sprites inteiramente sob a faixa são descartados na seleção
  OAM, liberando vagas; atributo da faixa recebe prioridade
  BG (`|=0x80`) e pixels de fundo viram valor 1 quando a
  paleta permite (cor1 = backdrop), nas 3 linhas.
- Escrita de paleta invalida conteúdo/atributos da faixa e
  marca o slot sujo; ctrl bit5 (8×16) suja a OAM.
- Compressão 28→20 quando há 4+ colunas de tile vazias nas
  3 linhas: descarta 4 colunas vazias (uma por quarto) e
  comprime 224→160 em vez de 256→160. HUD e logo ficam
  legíveis (`SPEED`, `km`, campos separados). Sem colunas
  vazias suficientes, volta à compressão 32→20. Layout
  recalcula em ativação/retrava ou quando conteúdo novo
  aparece numa coluna descartada.

## Modelo de custo

`maquina_gbc.rs`: GDMA 32 dots/bloco, DMA de OAM 640 dots,
paleta por cor alterada, prazo de VBlank de 4560 dots
explícito com função de orçamento e teste.

## Limites declarados

Corte lateral/vertical continua política em aberto (céu da
pista cortado, TIME OVER fora da janela, laterais do título/
mapa cortadas, sprites 64→40 e 10/linha). Opções comparativas
para o Gabriel escolher vão no pacote da entrega como
simulação offline, não ROM. Sem SameBoy nem hardware real
ainda; só mapper 0.
