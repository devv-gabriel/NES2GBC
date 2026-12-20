# Intermediário semântico (IR)

A IR é o produto central do sistema: o significado do jogo,
representado uma vez no PC, entre a máquina fiel do NES e a máquina
fiel do GBC. Código: `crates/semantica/src/ir_semantica.rs`
(elevador e tipos) e `crates/semantica/src/interpretador_ir.rs`
(interpretador de referência para o diferencial). Nomes em pt-BR,
como todo o projeto.

Não confundir com a IR antiga de `crates/ir/` (era opcode a opcode,
com flags explícitas e liveness), mantida para o tradutor antigo e
seus testes exaustivos.

## O que a IR representa

- **Blocos básicos** com sucessores tipados: queda para o próximo,
  ramo condicional, chamada (`JSR`) com contrato, retorno (`RTS`),
  salto indireto com conjunto de alvos conhecidos (estáticos +
  resolvidos pelo trace do oráculo).
- **Operações semânticas** dos 56 mnemônicos do 6502, com modo de
  endereçamento, flags produzidas/consumidas e região de memória
  classificada (RAM, PPU, APU, joypad, ROM, SRAM).
- **Efeitos tipados por domínio**, que é onde o significado mora:
  - vídeo: controle/máscara da PPU, rolagem, endereço e escrita de
    VRAM (com a janela do quadro em que acontece), paleta, DMA de
    OAM, pattern table, espelhamento;
  - som: escrita de APU classificada por canal e registrador;
  - controle: leitura de joypad;
  - tempo: fronteiras de NMI e orçamento por quadro.
- **Contratos** que o rebaixador pode explorar com prova: por
  exemplo, o driver de som do jogo de referência foi classificado
  (tick com chamador único dentro do NMI, comando atômico, rascunho
  exclusivo, um único leitor externo) — foi essa classificação que
  permitiu desacoplar o tick de áudio da lógica na etapa 5, e a
  detecção só liga se cada condição se verificar na IR.

`descrever()` produz uma listagem legível da IR para inspeção
humana; o protótipo original elevou a rotina de NMI inteira do
Antarctic Adventure (85 instruções → 39 nós em 14 blocos) com teste
diferencial de 2.570 casos e 0 divergências, antes de escalar para
o jogo inteiro.

## Elevação

O elevador combina:

1. **Descoberta estática** (`crates/descobrir/`): sementes nos
   vetores RESET/NMI/IRQ, seguindo ramos, chamadas e tabelas de
   salto indexadas — código alcançável só por tabela de ponteiros é
   a perda clássica que congela o jogo depois.
2. **Trace do oráculo**: roteiro determinístico de 1.800 quadros
   (título, Start, partida) executado na máquina fiel; todo endereço
   executado tem que estar elevado, e saltos indiretos ganham os
   alvos observados.
3. **Canonização de espelhos**: PRG de 16 KiB espelhada em
   $8000/$C000 (NROM-128) é canonizada para um endereço só; executar
   fora da PRG é erro declarado, não comportamento silencioso.

## Cobertura declarada (jogo de referência)

- **4.180 instruções elevadas em 1.401 blocos.**
- 8.503 de 16.384 bytes da PRG são código (**51,90%**); o resto é
  dado/tabela/CHR — classificado, não ignorado.
- Trace: **2.904/2.904 endereços executados elevados (100%)**.
- Saltos indiretos não resolvidos estaticamente: 3 — 2 resolvidos
  pelo trace (34 alvos) e 1 que não executou no roteiro, declarado.
- Alvos fora da ROM: 0. Conflitos de sobreposição: 1, declarado.

Cobertura é do roteiro medido, não de todas as entradas possíveis do
jogo. Um jogo novo sai com os números dele; cobertura baixa ou salto
não resolvido aparece no relatório do comando `analisar` como risco,
antes de gerar ROM.

## Interpretador da IR e diferencial

`interpretador_ir.rs` é uma CPU própria, separada da do oráculo, que
executa a IR usando só o barramento/dispositivos como hardware.
Comparar IR interpretada × oráculo quadro a quadro prova
CPU + elevação (1.800 quadros, 0 divergências no roteiro com partida
e no só-título). O modelo de dispositivos é compartilhado entre os
dois lados e **não** é provado por esse diferencial — para ele vale
a validação externa contra o FCEUX, com o limite declarado em
[`oraculo-e-verificacao.md`](oraculo-e-verificacao.md).

## Da IR para o GBC

A máquina do GBC consome a IR respondendo custo/capacidade por
efeito e por bloco; o rebaixador gera SM83 nativo com alocação de
registradores por bloco e rotinas específicas por efeito. Ver
[`arquitetura-maquina-semantica.md`](arquitetura-maquina-semantica.md).
Otimizações semânticas só entram com prova: fusões de latch/laço de
cópia detectadas pela máquina do GBC seguem propostas não aplicadas
enquanto a prova não fecha — declarado, não chutado.
