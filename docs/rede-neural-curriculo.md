# Rede neural: currículo e matriz de cobertura (etapa 14)

Resposta honesta à pergunta "ela possui tudo isso?": **não**. Até a
etapa 13 a rede era estreita — ordenação de equivalências (etapa 10,
ganho zero medido), classificador de padrões (etapa 12) e cor
(etapa 13). Na etapa 14 ela ganhou um programa de treino pelo
currículo definido por Gabriel, em frentes mensuráveis. O que segue
é a matriz item a item: o que a rede sabe com medição, o que é
determinístico (e deve continuar sendo) e o que falta.

Regra dura, em todas as frentes: **a rede propõe, a prova
determinística dispõe**. Abaixo do limiar de confiança (0,60) cai na
regra determinística; onde a dúvida é de execução, o destino é o
interpretador de reserva. Sem o laço de verificação a rede alucina
instruções plausíveis — por isso a verificação é parte do currículo,
não um acessório.

## Frentes treinadas na etapa 14 (medido)

Corpus sintético determinístico gerado no PC (protótipos de
características com ruído e deslocamento por família), held-out por
família nunca vista no treino, 50 épocas. Comando: `nes2gbc rede`.

| Frente (chave do perfil) | Classes | Treino | Held-out | Rede | Regra |
|---|---|---:|---:|---:|---:|
| `rede.codigo_dado` | código, tabela de ponteiros, texto, gráfico, música, dados de fase, comprimido | 3.920 | 980 | 97,1% | 68,1% |
| `rede.saltos` | tabela direta, lo/hi separados, RTS-trick, código na RAM, automodificável, nenhum | 3.360 | 840 | 95,0% | 55,5% |
| `rede.flags` | nenhuma, NZ, NZC, V, NZV, todas (liveness) | 3.360 | 840 | 97,5% | 64,5% |
| `rede.hram` | HRAM, WRAM morna, WRAM fria | 1.680 | 420 | 99,0% | 84,5% |
| `rede.rotinas` | upload PPU, controle, driver de som, descompressor, lógica, espera VBlank | 3.360 | 840 | 99,0% | 73,1% |
| `rede.camera_hud` | câmera segue, HUD Window, corte, tela única, split raster | 2.800 | 700 | 98,0% | 74,9% |
| `rede.audio` | pulsos, triângulo, ruído, DMC, driver completo, sem som | 3.360 | 840 | 97,0% | 67,6% |

Cobertura acima do limiar de confiança: 98,6–99,9% do held-out,
com precisão nos aceitos igual ou maior que a geral.

**Limite declarado:** precisão em corpus sintético prova que cada
frente aprende a estrutura das características; não prova acerto em
ROM comercial arbitrária. Isso exige corpus de traces reais
rotulados (PC executado = código, leitura = dado), que é a próxima
fase do programa. Por isso todas as frentes nascem **desligadas** no
perfil (`rede.<frente> = nao`): ligar é decisão do usuário, e
nenhuma proposta entra na ROM sem a porta de prova.

Frentes anteriores, também medidas: padrões (etapa 12) 100,0% em
980 reservados contra 98,0% da regra; cor (etapa 13) ΔE 5,53 contra
6,99 da determinística em 615 reservados, ganho de tabela −11%
atrás da porta, desligada por padrão; ordenação de equivalências
(etapa 10) ganho zero medido, desligada.

## Matriz do currículo (0–12)

Legenda: **rede** = aprendido com medição; **determinístico** =
regra/prova no código, correto assim; **falta** = não feito.

0. **Entrada** (iNES/NES 2.0, mapper, mirroring, bateria, trainer,
   região, CHR-ROM/RAM, vetores): determinístico (crate `ines`).
   CHR-RAM em runtime: determinístico parcial (UxROM provado).
1. **Análise do binário**: rede (`codigo_dado`, `saltos`, `rotinas`)
   sobre características; descoberta determinística por trace do
   oráculo continua sendo a verdade de código executado. Falta:
   corpus de traces reais rotulados e previsão de alvo de salto
   validada contra trace.
2. **CPU 6502→SM83**: determinístico (151 opcodes, flags, carry
   invertido, endereçamento, pilha, bug JMP($xxFF), ciclos).
   Rede: liveness de flags (`flags`). Falta: opcodes ilegais no
   rebaixador (oráculo os conhece; geração recusa/declara),
   superotimização aprendida verificada por equivalência.
3. **SM83 válido**: determinístico (tabela de opcodes conferida;
   11 indefinidos nunca gerados). Não é tarefa para rede.
4. **Memória/mappers**: determinístico (NROM/UxROM/CNROM geram;
   MMC1 parcial sem `.gbc`; MMC3/AxROM faltam). Rede: variáveis
   quentes para HRAM (`hram`). Falta: trampolins aprendidos,
   remapeamento 8 KB (MMC3), CHR meio de frame via HDMA provado.
5. **PPU**: determinístico (loopy v/t/x/w, toggle, leitura
   bufferizada, espelhamentos, OAM, sprite-0, PPUMASK com
   ênfase/cinza desde a etapa 13, tempo 341×262). Falta: bug de
   overflow de sprites fiel, pulo de dot em frames ímpares provado.
6. **Vídeo GBC**: determinístico (tiles planares→intercalados,
   atributos por tile, Window, DMA/HDMA, orçamento de VBlank).
   Rede: câmera/HUD (`camera_hud`) e cor (etapa 13). Falta:
   prioridade/corte/flicker de sprites aprendido, fila de escritas
   PPU com modelo de custo aprendido.
7. **Viewport/jogabilidade**: determinístico parcial (HUD em Window
   com refluxo provado, corte declarado). Rede: decisão
   câmera/HUD/corte. Falta: câmera seguindo jogador materializada
   (localizar variável de posição), tela única redesenhada, PAL.
8. **Áudio**: determinístico (canais, fórmulas de período,
   envelope/length, tick desacoplado). Rede: identificação de
   driver/canais (`audio`). Falta: DMC aproximado, sweep fiel,
   extração de partitura do driver.
9. **IO/interrupções/tempo**: determinístico ($4016→$FF00,
   NMI→VBlank, polling, double speed). Falta: IRQ de mapper→STAT
   provado (depende de MMC3), HALT+interrupção como equivalência
   geral, detecção de dependência de timing exato.
10. **Cartucho GBC**: determinístico (header, MBC5, checksums).
    Falta: SRAM com bateria materializada, trampolins gerais.
11. **Casos especiais**: falta quase tudo (áudio de expansão
    VRC6/VRC7/N163/Sunsoft 5B/MMC5/FDS, PAL, open bus, DMA do DMC,
    corrida em $2002, efeitos meio de frame) — declarado, recusado
    ou aproximado com motivo, nunca silencioso.
12. **Treino/verificação**: rede com held-out por família, confiança
    calibrada com limiar e fallback, porta de prova determinística,
    diferencial longo 32.400 quadros. Falta: contraexemplos de
    divergência real virando dado automaticamente, recompensa
    equivalência→ciclos→tamanho em laço fechado, pares 6502↔SM83
    gerados em massa validados por emulação diferencial.

## Como ligar uma frente

No arquivo `.perfil` ou com `--ajuste`:

```text
rede.codigo_dado = sim
rede.saltos = sim
```

O relatório de conversão declara cada frente e sua origem. Ligar
não muda a ROM do Antarctic Adventure hoje: as frentes propõem para
a análise; quem decide continua sendo a prova.

## Etapa 15: traces reais, frentes novas, laço fechado, autotreino e relato

### Corpus de traces reais (leave-one-ROM-out)

Comando: `nes2gbc rede trace <rom.nes> [--quadros N]` (padrão 1800).
O oráculo executa a ROM do usuário + 6 sintéticas próprias
(mappers 0/1/2/3); rótulos do observado: PC executado = código,
bloco não executado = dado (subclasse por heurística declarada;
`musica` sem rótulo confiável), alvos de salto observados, papel de
rotina pelo efeito dominante do corpo contíguo, scroll/APU por
janela de 30 quadros, liveness de flags estática sobre instruções
executadas, HRAM por referência estática ponderada pela execução
(o trace não registra acessos à RAM — proxy declarado). Held-out =
a ROM inteira fora do treino. Nenhuma ROM entra em pacote; o corpus
é gerado localmente na máquina do usuário.

Medido com Antarctic Adventure (tradução, CRC `36024195`, 1800
quadros, 17.291.643 instruções, 2.709 exemplos) + sintéticas:

| Frente | Held-out total | Trace | Sintético etapa 14 | Misto | Antarctic fora do treino (trace/regra) |
|---|---:|---:|---:|---:|---|
| `codigo_dado` | 9.670 | 97,5% | 0,0% | 96,9% | 54,7% / 51,3% |
| `saltos` | 262 | 99,2% | 0,0% | 99,2% | 99,2% / 0,0% |
| `flags` | 2.203 | 69,0% | 5,4% | 71,8% | 69,1% / 4,5% |
| `hram` | 176 | 72,2% | 47,2% | 56,8% | 72,2% / 33,5% |
| `rotinas` | 145 | 5,5% | 21,4% | 7,6% | 5,5% / 62,8% |
| `camera_hud` | 420 | 100,0% | 58,1% | 85,7% | 100,0% / 0,0% |
| `audio` | 420 | 95,5% | 0,0% | 95,5% | 68,3% / 93,3% |

Leitura honesta: (1) o corpus sintético da etapa 14 **não transfere**
para características reais (≈0% em várias frentes) — os 95–99% de
antes mediam o protótipo, não ROM; (2) trace transfere bem em
saltos/câmera/áudio/código nas sintéticas, mas Antarctic fora do
treino é bem mais difícil (código 54,7%); (3) `rotinas` LORO é fraco
porque o treino só tem ~34 rotinas sintéticas, distribuição muito
diferente da ROM real — falta corpus de mais ROMs reais (que só o
usuário pode fornecer, localmente); (4) misturar sintético quase
nunca ajuda. Por isso o autotreino por ROM abaixo importa: dentro
da própria ROM os números são outros.

### Autotreino por ROM junto do perfil (GUI)

Contrato exato (aceita `--idioma en|es`; saída parseável):

```text
nes2gbc rede treinar <rom.nes> [--perfil <arquivo.perfil>] [--quadros N]
nes2gbc rede estado <rom.nes> [--perfil <arquivo.perfil>]
nes2gbc rede exportar <rom.nes> <saida.perfil>
nes2gbc rede importar <rom.nes> <entrada.perfil>
nes2gbc rede frente <rom.nes> <frente> sim|nao [--perfil ...]
```

Saída por frente: `rede.<frente>: precisao X% (regra Y%) confianca
Z% exemplos N contraexemplos M ligada=sim|nao`. Estado local
versionado (v1) no arquivo companheiro `<perfil>.rede` ou, sem
`--perfil`, `<rom>.perfil.rede` ao lado da ROM: CRC da ROM, rodadas,
por frente precisão/regra/confiança/exemplos/contraexemplos/pesos
(texto opaco reversível) e relatos. Cada `rede treinar` é uma rodada
incremental (a GUI chama após gerar): retreina com o corpus de trace
daquela ROM (held-out por balde interno), acumula contraexemplos
(erros no held-out + relatos abertos da frente) e reaproveita o
estado nas próximas. Exportar grava `<saida>.perfil` +
`<saida>.perfil.rede`; importar valida CRC/versão e recusa estado de
outra ROM. Treino 100% local, nada sai da máquina; porta de prova
determinística continua obrigatória — nenhuma frente ligada muda a
ROM sem prova. **Se a precisão cair abaixo da regra determinística,
a frente desliga, volta ao determinístico e a saída declara**
`precisao caiu abaixo da regra deterministica; voltou ao
deterministico (fallback)`.

Medido no Antarctic (rodada 1, held-out interno): `codigo_dado`
76,1% (regra 44,6%), `saltos` 100,0%, `flags` 54,4% (4,2%),
`hram` 94,3% (25,7%), `rotinas` 82,8% (72,4%), `camera_hud` 100,0%,
`audio` 100,0% (91,7%).

### Frentes novas (classificação ≠ materialização)

13 frentes no perfil (`rede.<frente>=sim|nao`, todas desligadas por
padrão; ligar frente nova no `construir` nunca recusa a conversão).
Held-out medido (`nes2gbc rede`, corpus gerado no PC; `ilegais` usa
o espaço real dos 105 opcodes ilegais, held-out por nibble alto):

| Frente | Classes | Held-out | Rede | Regra | O que continua faltando (materializar) |
|---|---|---:|---:|---:|---|
| `rede.ilegais` | slo/rla, sre/rra, sax/lax, dcp/isc, nop, kil, instável, imediato | 1.209 | 71,1% | 8,3% | Oráculo/rebaixador não executam ilegais; extrapolar nibble é difícil e a tabela determinística é a verdade — rede é só triagem |
| `rede.mapper_irq` | mmc3+irq, mmc3, axrom, outro, sem mapper | 700 | 99,1% | 80,3% | MMC3/AxROM não existem no oráculo/gerador; IRQ→STAT sem prova (depende do MMC3) |
| `rede.camera_jogador` | segue x, segue xy, autoscroll, fixa, split | 700 | 98,9% | 77,4% | Localizar a variável de posição do jogador e materializar câmera no GBC |
| `rede.audio_detalhe` | dmc, sweep, partitura, envelope, sem detalhe | 700 | 100,0% | 82,1% | DMC aproximado, sweep fiel e extração de partitura no runtime |
| `rede.sram_bateria` | sram+bateria, sram, sem sram, trainer | 560 | 99,5% | 76,8% | SRAM com bateria materializada (MBC5+RAM+bateria, save persistente) |
| `rede.especiais` | áudio expansão, PAL, open bus, FDS, NTSC comum | 700 | 99,6% | 79,6% | Chips de expansão, timing PAL e open bus no oráculo — tudo declarado/recusado |

Precisão alta nas frentes de triagem mede padrão gerado no PC, não
ROM comercial arbitrária — mesma honestidade da etapa 14, agora com
o contraste do trace real acima.

### Laço fechado divergência → contraexemplo

`crates/rede_neural/src/laco.rs`: divergência do diferencial/porta
vira contraexemplo rotulado replicado por peso (não equivalente e
confiança alta pesam mais), retreina e remede precisão nos
contraexemplos e num held-out intocado, erro de calibração (ECE) e
fração em fallback. Recompensa declarada lexicográfica:
**equivalência > ciclos > tamanho** (não equivalente = −1000;
1 ciclo vence 99 bytes). Abaixo do limiar 0,60 a decisão cai na
regra determinística. Teste com divergência sintética injetada
prova o laço aprendendo sem derrubar o held-out; o laço não prova
equivalência — quem prova é o diferencial.

### Relatar problema nesta ROM

```text
nes2gbc relato registrar <rom.nes> --categoria <chave> --descricao <texto> [--momento <texto>] [--anexo <arquivo>] [--perfil ...]
nes2gbc relato listar <rom.nes> [--perfil ...]
nes2gbc relato estado <rom.nes> <id> relatado|corrigido|aguardando_reteste|confirmado|persiste [--perfil ...]
```

Categorias: `cor|mapa|hud_contador|grafico_buracos|som|lentidao|
controle|progressao|travou`. Listar imprime uma linha por problema:
`problema.<categoria>: estado=relatado|corrigido|aguardando_reteste
<detalhe>`. O relato persiste no estado da ROM (CRC), exportável
junto do perfil treinado; anexo existente é copiado para
`<estado>.anexos/` (senão guarda só a referência). Entra como
contraexemplo/prioridade da frente correspondente (`som`→`audio`,
`hud_contador`→`camera_hud`, `progressao`/`travou`→`saltos`,
`lentidao`→`hram`, `controle`→`rotinas`, `grafico_buracos`→
`codigo_dado`, `mapa`→`camera_jogador`; `cor` é da apresentação,
fora das 13 frentes) e o relatório da conversão seguinte lista os
problemas conhecidos ainda não confirmados.
