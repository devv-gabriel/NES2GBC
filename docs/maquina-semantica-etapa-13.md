# Etapa 13 — cores corretas no LCD real e rede de cor

[Português](maquina-semantica-etapa-13.md) | [English](en/semantic-machine-stage-13.md) | [Español](es/maquina-semantica-etapa-13.md)

Gabriel testou a etapa 12 no CGB-001 real: melhor, **porém as cores
estão incorretas**. Ele tinha razão, e não era só o LCD: a tabela de
cor das etapas até a 12 tinha matizes errados contra a referência
NES, branco em 29/31 e nenhuma compensação do LCD reflexivo.
**Não é 100%**: a cor exata no LCD só o CGB-001 dele confirma, e
buracos/progressão seguem pendentes de confirmação dele.

## Diagnóstico (oráculo × tabela gerada)

Referência declarada: paleta clássica do 2C02 em RGB888. O NES não
tem um RGB único (o 2C02 gera vídeo composto NTSC e cada TV
decodifica de um jeito; discussão na NESdev Wiki, "PPU palettes"),
então todo erro abaixo é medido contra essa referência, com ΔE
CIE76 (Lab) entre a cor vista e a referência.

O oráculo no Antarctic (3.600 quadros do roteiro) usa só 10 índices
— `00 0F 12 26 27 29 2C 30 38 3D` — e nunca escreve ênfase/cinza no
$2001 (só `$00`, `$06` e `$1E`). Nos índices usados, a tabela antiga
errava assim (RGB555 expandido):

| Índice | Referência | Etapa 12 | Erro |
|---|---|---|---|
| $12 azul (logo, pinguim, mapa) | #0058F8 | #3131EE | roxo, não azul |
| $38 amarelo (detalhes) | #F8D878 | #CDD57B | esverdeado |
| $3D branco rosado (montanhas) | #F8D8F8 | #A4A4A4 | cinza |
| $2C ciano (buracos) | #00E8D8 | #39B4CD | escuro e azulado |
| $30 branco (neve, HUD) | #FCFCFC | #EEEEEE | 29/31, e $20 = $30 |
| $00 cinza | #7C7C7C | #525252 | escuro demais |

Verificado com prova, sem erro: ordem dos bytes em BCPS/OCPS (baixo
primeiro), canais R bits 0-4/G 5-9/B 10-14, backdrop universal pela
sombra do slot 0, fundo × sprite na mesma tabela, atributos. Erros
reais encontrados: matizes acima, branco 29/31, $20 e $30 idênticos,
e **ênfase de cor (bits 5-7) e cinza (bit 0) do $2001 ignorados** —
o Antarctic não usa, mas jogo genérico usa.

Separando LCD de erro real: o LCD reflexivo do GBC lava a cor
(mistura canais e capa em 30/31; modelo de emuladores descrito no
artigo de cor do bsnes). Mesmo com a tabela perfeita para monitor,
no hardware ela sai apagada. Mas matiz roxo/esverdeado/cinza não é
efeito de LCD nem de câmera: era a tabela.

## Correção genérica via perfil

Nova chave **`apresentacao.paleta = viva-lcd | fiel | legada`**
(padrão `viva-lcd`, também na GUI, nos três idiomas), tabelas
geradas no PC como constantes — custo zero na ROM:

- **`viva-lcd`** (padrão): inversa do modelo de lavagem do LCD
  sobre a referência, para a cor *vista no CGB-001* chegar perto da
  referência NES. No emulador sem simulação de LCD ela parece
  saturada demais — declarado, é de propósito. Branco em 31/31.
- **`fiel`**: RGB555 mais próximo da referência por arredondamento
  (não truncamento), cinzas $00/$10/$20/$30 distintos. Fiel num
  monitor, lavada no LCD real.
- **`legada`**: tabela das etapas até a 12, byte a byte, como saída
  de emergência. A ROM não sai byte-idêntica à da etapa 12 porque o
  runtime ganhou ênfase/cinza; a tabela, sim.

Ênfase/cinza genéricos no runtime: mudar os bits recalcula as 32
sombras RGB555 (cinza mascara o índice para a linha de brilho;
ênfase atenua canal não enfatizado a 3/4, aproximação NTSC — no
PAL vermelho/verde trocam, declarado) e suja todos os slots.
Sem mudança de bits, custo de uma comparação por escrita de máscara.
Prova: ROM sintética própria `gerar-rom-teste-enfase` alternando
normal/ênfase vermelha/ênfase azul/cinza, capturada no PyBoy.

## Rede neural para as cores

A pedido de Gabriel, a rede local também foi treinada para o
mapeamento de cor, com a regra dura mantida: **rede propõe, prova
dispõe**.

- Corpus: 3.072 pares (índice NES × contexto backdrop/fundo/sprite
  × 8 ênfases × políticas viva-lcd/fiel), alvo = melhor RGB555 de
  uma busca local por ΔE perceptual com gama do LCD.
- Held-out: 615 amostras nunca treinadas. ΔE médio: **rede 5,53**,
  conversão determinística 6,99, ótimo da busca 4,46; a rede vence
  a determinística em 47,8% do held-out (200 épocas, semente fixa).
- Porta de prova: sugestão só entra na tabela se o ΔE exato for
  menor. Na `viva-lcd`, 36/64 sugestões aceitas e o ΔE médio da
  tabela cai de 9,94 para 8,81 (−11%).
- **Desligada por padrão** (`desempenho.rede_neural = nao`): o ganho
  é medido contra o modelo de LCD declarado, não contra o CGB-001,
  e treinar custa segundos na conversão. Com `= sim`, o relatório
  da conversão imprime todos os números acima. Declarado também: a
  busca determinística acharia o ótimo sem rede — a rede é treinada
  e medida contra ele, não é necessária para achá-lo.

## Validação

Números finais no relatório da etapa 13 do pacote de entrega:
suíte, diferencial longo de 32.400 quadros, velocidade da partida,
soak de 36.000 quadros, sintéticas UxROM/CNROM/enfase e capturas
antes/depois com simulação de LCD.

## Limites declarados

- Cor exata no LCD só o reteste no CGB-001 confirma; o modelo de
  lavagem é aproximação de emulador, não medição do aparelho dele.
- Azul puro e outros extremos não cabem na gama do LCD: saturam.
- Ênfase é aproximação 3/4 em NTSC; PAL troca vermelho/verde.
- Buracos da pista e progressão de fase: seguem pendentes de
  confirmação no hardware, como na etapa 12.
- SameBoy/BGB continuam indisponíveis neste ambiente.
