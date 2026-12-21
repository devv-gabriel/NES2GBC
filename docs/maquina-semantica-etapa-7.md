# nes2gbc — etapa 7: desempenho e diferencial longo

Base: etapa 6. Meta declarada: 60,1 quadros de lógica/s na partida do
Antarctic Adventure, eliminando telas repetidas. **A meta não fechou.**
Esta etapa entrega otimizações medidas, o gargalo restante localizado
em ciclos T e uma verificação diferencial longa, sem declarar 60/s.

## Resultado medido primeiro

Há uma discrepância de método que precisa ficar explícita. O número
histórico da etapa 6 foi 600 quadros de lógica em 726 quadros GBC no
PyBoy CGB = 49,36/s. O script de medição reconstruído nesta etapa,
alinhando título por 360 quadros de lógica, Start por 10 e depois
600 quadros de lógica, mediu a ROM da etapa 6 em 801 quadros GBC =
44,74/s e a ROM da etapa 7 em 780 quadros GBC = **45,94/s**. Portanto:

- comparação válida pelo mesmo método reconstruído: **801 → 780
  quadros GBC**, 44,74 → 45,94/s;
- não é válido dizer que a etapa 7 caiu de 49,4 para 45,9, porque os
  métodos/alinhamentos diferem;
- também não é válido declarar 49,4 ou 60,1 para a etapa 7 sem
  reproduzir o método histórico exato.

No método reconstruído, o título da etapa 7 mediu 60 quadros de
lógica em 60 quadros GBC = **59,73/s**. Na partida, a distribuição de
quadros de lógica por quadro GBC foi `{0: 217, 1: 541, 2: 12, 3: 5,
4: 5}`: **217/780 = 27,8% de telas repetidas**. O tempo decorrido foi
182.582 T por quadro de lógica no PyBoy, contra orçamento aproximado
de 139.600 T: excesso médio de cerca de **42.982 T/quadro**.

## Perfil interno antes/depois

Simulador SM83 próprio, mesma carga de 600 quadros de lógica. Ele é
instrumento de perfil, não prova de hardware; a prova externa é o
PyBoy e, depois, o CGB-001 real.

| Medição interna | Etapa 6 | Etapa 7 |
|---|---:|---:|
| Total decorrido | 185.953 T/quadro | 183.556 T/quadro |
| Espera no nó `$F291` | 43.428 T/quadro | 53.218 T/quadro |
| Trabalho | 142.525 T/quadro | **130.337 T/quadro** |
| Entradas no despachante | 29,6/quadro | **7,3/quadro** |
| Pior intervalo | ~4,29 milhões T | **3.710.124 T** |
| Intervalos acima de 140.448 T | não registrado no mesmo resumo | **319/600** |

O trabalho médio caiu 12.188 T/quadro e ficou abaixo do orçamento
médio de 139.600 T. Isso não basta: a distribuição continua bimodal.
Fases baratas esperam na fila de NMI; fases caras saturam a fila
(teto 32; 145 entregas amostradas com pendente 32) e produzem telas
repetidas. Não dá para “bancar” tempo executando lógica adiantada sem
quebrar a amostragem do joypad.

Intervalos entre entregas na etapa 7: mínimo 33.368 T, p25 140.424 T,
mediana 140.460 T, p75 170.012 T, p95 420.108 T, máximo 3.710.124 T.
Excesso total sobre o período GBC: 31.484.868 T; folga abaixo do
período: 5.620.256 T. Piores intervalos: 3.710.124 T no quadro de
lógica 455 e 2.128.212 T no quadro 251, transições de cena com
explosão de upload de VRAM via `$2007`.

**Gargalo restante:** não é a média de trabalho; é a distribuição.
Para 60,1/s seria preciso trabalho ≤ ~139,6 mil T em praticamente
todo quadro, sem stalls de transição de milhões de T e sem saturar a
fila. O excesso decorrido médio medido no PyBoy é ~42.982 T/quadro;
no simulador, o excesso de intervalos sobre o período soma
31,48 milhões T em 600 quadros.

## Otimizações aplicadas

Somente otimizações com caminho de retorno exato ou especialização
decidida por estado equivalente:

- **JSR/RTS nativo:** JSR conhecido empilha retorno−1, registra banco
  do chamador e usa `CALL`; RTS confere byte a byte o par desempilhado
  da pilha emulada antes de retornar. Truque de RTS, pilha adulterada,
  TXS ou RTS sem quadro caem no despachante. Profundidade máxima
  medida: 8; SP mínimo `$FFCA` (52 bytes). Despachante: 29,6 → 7,3
  entradas/quadro.
- **`aplicar_oam` especializado** por título/HUD/sem HUD e 8×8/8×16,
  sem reler estado por sprite, mantendo ordem e teto de 40 sprites.
- **Shims preservando BC/DE** e saltos de cauda em leitura de estado
  PPU, OAM, escrita de VRAM e joypad.
- **`escrever_ppu_dados` reescrito** no caminho de nametable com
  A/HL/HRAM, marcas de faixa e lista de sujos mais baratas.
- **`dma_direto` desenrolado ×16**, `faixa_conta` especializado por
  linha, cache de rolagem loopy, `faixa_render28` com bases CHR
  pré-computadas, NMI com empilhamento inline.
- **Cache da condição de sprite 0** em HRAM, invalidado em máscara,
  DMA de OAM e escrita de OAM; fim de `ler_ppu_estado` enxuto.
  Entradas finais: 41,5/quadro, principalmente polling de sprite 0.

Componentes do perfil, antes → depois no perfil intermediário da
etapa 7: despachante+sem cache ~12.024 → ~2.530 T/quadro;
`dma_direto_laco` 6.187 → 5.407 T/quadro; `faixa28_pixel` 4.178 →
3.049 T/quadro; sincronização de rolagem ~2.178 → ~1.838 T/quadro.
Algumas cadeias sobem no perfil porque a fase das transições muda;
por isso o relatório usa total, trabalho, intervalos e PyBoy, não um
componente isolado.

Um defeito importante foi encontrado e corrigido no caminho: a
emissão inicial do RTS usou `EX [SP],HL` (`E3`), instrução Z80 ilegal
no SM83. O simulador próprio implementava e escondia; o PyBoy travou.
`E3` voltou a ser ilegal no simulador, o montador perdeu o emissor e
o RTS passou a usar HRAM temporária. Lição registrada: validar no
PyBoy a cada mudança de emissão.

## Diferencial longo IR × oráculo

Novo exemplo `diferencial_longo`: seis roteiros determinísticos,
comparação integral de `QuadroReferencia` quadro a quadro — RAM, OAM,
paleta, hash de VRAM, efeitos, escritas de APU, registradores e
ciclos.

| Cenário | Quadros | Divergências |
|---|---:|---:|
| sem entrada | 3.600 | 0 |
| partida parada | 7.200 | 0 |
| partida variada | 7.200 | 0 |
| SELECT uma vez + START | 3.600 | 0 |
| SELECT duas vezes + START | 3.600 | 0 |
| exploração de menus/partida | 7.200 | 0 |
| **Total** | **32.400** | **0** |

União dos traces: **3.328 endereços executados**, 311.745.928
instruções no oráculo; elevação de 4.180 instruções em 1.401 blocos;
**3.328/3.328 endereços executados elevados = 100,0%**. Saltos
indiretos observados: `$E38A`, `$F76B` e `$F9A8`, todos resolvidos
pelo trace unido; alvos fora da ROM: 0; conflitos de sobreposição: 1.

A variável de cena observada em RAM `$00` assumiu os valores
`$00, $01, $02, $03, $04, $05`, com 117 transições nos seis cenários.
Alcançado e comparado: título/menu, mapa/transição, partida comum,
partida variante após SELECT+START, retorno a `$00/$01`, ciclos de
nova partida e pulsos periódicos de START/SELECT/A/B/direções.

**Não provado / não alcançado como cena rotulada:** seleção individual
LEVEL 1/2/3 como variável identificada, fases avançadas, fim de fase,
Game Over rotulado, pausa e retorno ao título por um comando
específico. Os roteiros alcançam ciclos completos e a variante
SELECT+START, mas não identificam a variável de nível nem provam
essas cenas pelo nome. Isso fica declarado, não omitido.

## ROM no PyBoy × oráculo

RAM NES em `$C000–$C7FF` da ROM comparada à RAM do oráculo no roteiro
com Start/direcional, botões aplicados por quadro de lógica:

| Quadro de lógica | Bytes diferentes de 2.048 |
|---:|---:|
| 300 | 8 |
| 600 | 325 |
| 900 | 149 |

Procurando deslocamento de −5 a +5 quadros, os mínimos foram 8, 320 e
91. A divergência tardia é da classe já declarada: fase de
amostragem do joypad, estado do driver de áudio desacoplado e sprite
0 virtual. Não é uma prova de identidade quadro a quadro da ROM; a
prova integral é IR × oráculo acima.

## Validação

- Suíte: **109/109** testes (`cargo test --workspace`).
- PyBoy CGB: título/menu/mapa/partida capturados; HUD presente com
  1P/HI/STAGE/TIME/REST/SPEED; mapa ANTARCTICA sem barra preta.
- Áudio capturado tocando. Na mesma rota curta de comparação,
  etapa 6 e etapa 7 deram RMS 2,29 e pico 15; o tick desacoplado não
  foi alterado, mantendo o andamento ~99% já provado. A captura longa
  da entrega tem RMS 2,51, pico 15, com trechos de silêncio do ciclo
  título/partida.
- Soak: **36.000 quadros GBC** sem congelar; lógica avançou 9.418
  quadros nesse roteiro.
- ROM: 512 KiB, GBC-only `$C0`, MBC5+RAM `$1A`, checksum de cabeçalho
  `$22` e checksum global conferidos.

## Limites honestos

- **Não é 60,1/s e não é 100%.** Partida medida em 45,94/s pelo
  método reconstruído; 27,8% de telas repetidas.
- Só mapper 0/NROM. Sem SameBoy. Sem reteste da etapa 7 no hardware
  real CGB-001 + GB Pro+ REV.H. GUI Windows não compilada neste
  ambiente.
- HUD/título da etapa 6 seguem aguardando prova no hardware; as
  capturas PyBoy da etapa 7 não substituem esse teste.
- Envelope/length de som aproximados, sem DMC/sweep; sprite 0
  aproximado; compressão da faixa deforma HUD/logo; sprites 64→40.
- Fases avançadas, fim de fase, Game Over rotulado, pausa e LEVEL
  1/2/3 como variável identificada continuam sem prova no diferencial
  longo.
