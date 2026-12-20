# nes2gbc: arquitetura de um recompilador estático NES → Game Boy Color

> **Documento histórico** (era opcode a opcode, 0.1–0.5.5). A arquitetura atual é a máquina semântica: ver [`arquitetura-maquina-semantica.md`](arquitetura-maquina-semantica.md) e o índice em [`README.md`](README.md).


Documento de design de um tradutor que lê o binário de um jogo de NES (CPU 6502), constrói uma representação intermediária e gera código para o Game Boy Color (CPU SM83).

> **Status:** proposta de design. As técnicas vêm da discussão sobre recompilação estática; nada aqui descreve uma ferramenta existente. O ROM de entrada deve ser fornecido pelo próprio usuário.

## Sumário

1. [Contexto e referências](#1-contexto-e-referências)
2. [Princípios](#2-princípios)
3. [Workspace](#3-workspace)
4. [Pipeline](#4-pipeline)
5. [Tipos centrais](#5-tipos-centrais)
6. [Estágios](#6-estágios)
7. [Runtime e shims](#7-runtime-assembly-e-shims)
8. [Entradas e CLI](#8-entradas-e-cli)
9. [Verificação](#9-verificação)
10. [Marcos](#10-marcos)
11. [Riscos](#11-riscos)

---

## 1. Contexto e referências

Projetos encontrados durante a pesquisa (descrições resumidas, não verificadas tecnicamente):

| Projeto | O que é | Link |
|---|---|---|
| Castlevania GBC (GZO) | Port NES→GBC distribuído como patch BPS aplicado ao ROM do usuário; modo de velocidade dupla do GBC | https://ko-fi.com/s/f025d1438a |
| NESgen | Recompilação estática de ROMs de NES para C (trabalho de disciplina, Univ. de Toronto) | https://www.github.com/Xenomega/NESgen |
| YoshiNESRecomp | Recompilação estática de Yoshi (NES) para PC | https://raw.githubusercontent.com/mstan/YoshiNESRecomp/HEAD/README.md |
| GB Recompiled | Recompilador estático de Game Boy para C, com traces de execução para completar a análise estática | https://korben.info/en/gb-recompiled-roms-game-boy-native-c.html |

O Castlevania GBC mostra que o caminho NES→GBC é viável por jogo. Não encontrei detalhes técnicos do pipeline deles, então este documento propõe um desenho próprio.

## 2. Princípios

- **Tradutor em Rust, runtime em assembly SM83.** O tradutor roda no PC. O runtime (boot, dispatcher, interpretador, shims) roda no GBC.
- **Cada estágio gera um artefato inspecionável:** CFG, IR, assembly, tabela de layout.
- **Determinismo:** a mesma entrada gera o mesmo ROM, byte a byte. Usar `BTreeMap` em vez de `HashMap` onde a ordem afeta a saída.
- **Correção antes de desempenho.** A verificação (seção 9) faz parte do projeto.
- **"Perfeito" é correto na prática**, não em absoluto: descobrir todo o código alcançável de um programa arbitrário é indecidível. A combinação de análise estática, traces, dicas manuais, interpretador de reserva e teste diferencial cobre as lacunas umas das outras.

## 3. Workspace

```
nes2gbc/
├─ crates/
│  ├─ ines/       # parser iNES/NES 2.0, mappers (layout de bancos)
│  ├─ mos6502/    # tabela de opcodes, decodificador, semântica de referência
│  ├─ discover/   # descoberta de código, CFG, merge de traces e dicas
│  ├─ ir/         # IR, lowering 6502→IR, passes, interpretador da IR
│  ├─ sm83/       # modelo de instruções, seleção, peephole, simulador mínimo
│  ├─ layout/     # empacotamento em bancos, trampolins, tabela do dispatcher
│  ├─ hints/      # arquivo de dicas por jogo (serde + toml)
│  ├─ difftest/   # harness de teste diferencial
│  └─ cli/        # binário `nes2gbc` (clap)
└─ runtime/       # assembly SM83 (RGBDS): boot, dispatcher, interp6502, shims
```

Dependências principais: `bitflags`, `petgraph`, `serde`/`toml`, `thiserror` (bibliotecas), `anyhow` (CLI), `tracing`, `proptest` e `insta` (snapshots).

## 4. Pipeline

```
.nes ─► ines ─► mos6502::decode ─► discover ◄── trace.bin, hints.toml
                                      │
                                    CFG + funções
                                      │
                                 ir::lower
                                      │
        passes: classificação de regiões → pilha → liveness de flags → fusão
                                      │
                        sm83::select ─► peephole
                                      │
              layout::pack (bancos, trampolins, tabela do dispatcher)
                                      │
              emissão (.asm + .sym) ─► rgbasm/rgblink ─► .gbc (ou patch .bps)
```

## 5. Tipos centrais

**Endereços qualificados por banco.** O mesmo endereço de CPU pode ser bancos diferentes, então o endereço sozinho não identifica o código.

```rust
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Loc { pub bank: u16, pub addr: u16 }   // bank = índice da página PRG

pub trait Mapper {
    fn name(&self) -> &'static str;
    fn fixed_window(&self) -> Option<(u16, u16, u16)>;        // (início, fim, banco)
    fn switch_write(&self, addr: u16) -> Option<BankSwitch>;  // escrita em $8000+ troca banco
    fn irq_source(&self) -> Option<IrqKind>;                  // ex.: contador de scanline do MMC3
}
```

**Decodificador.** A tabela de 256 entradas é uma `const`, com os opcodes ilegais marcados.

```rust
pub enum AddrMode { Imp, Acc, Imm, Zp, ZpX, ZpY, Abs, AbsX, AbsY, Ind, IndX, IndY, Rel }

pub struct Insn {
    pub loc: Loc, pub op: Mnemonic, pub mode: AddrMode,
    pub operand: u16, pub len: u8, pub cycles: u8,
}

// KIL/indefinido = evidência de que a região é dado
pub fn decode(rom: &Rom, loc: Loc) -> Result<Insn, DecodeError>;
```

**IR com flags explícitas.** As flags aparecem na IR para que o passo de liveness possa removê-las. Tipos auxiliares (`Reg`, `Opnd`, `AluOp`, `Cond`, `BlockId`, `FuncId`, `TableId`, `RetKind`) omitidos por brevidade.

```rust
// sintaxe do bitflags 1.x; na 2.x os derives são explícitos
bitflags! {
    pub struct Flags: u8 {
        const C = 1; const Z = 2; const I = 4; const D = 8;
        const V = 0x40; const N = 0x80;
    }
}

pub enum MemRef {
    Direct    { region: Region, addr: u16 },  // endereço conhecido na tradução
    Indexed   { base: u16, index: Reg },      // abs,X  abs,Y
    IndirectY { ptr: u8 },                    // (zp),Y
    IndirectX { ptr: u8 },                    // (zp,X)
}

pub enum Region {
    ZeroPage, Stack, Ram, Ppu(u8), Apu(u8), Io, MapperReg, PrgRom(Loc), Sram,
}

pub enum Inst {
    Mov   { dst: Reg, src: Opnd },
    Alu   { op: AluOp, dst: Reg, rhs: Opnd, defs: Flags, live: Flags }, // live ⊆ defs
    Cmp   { lhs: Reg, rhs: Opnd, defs: Flags, live: Flags },
    Load  { dst: Reg, src: MemRef },
    Store { src: Reg, dst: MemRef },
    Push(Reg), Pull(Reg), Php, Plp,
}

pub enum Term {
    Fall(BlockId), Jump(BlockId),
    Branch { cond: Cond, taken: BlockId, fall: BlockId },
    Call   { target: FuncId, native: bool, ret: BlockId },
    Ret(RetKind),                              // Native | Emulated
    IndirectJump { table: Option<TableId> },   // sempre via dispatcher
    Rti,
}
```

## 6. Estágios

### 6.1 `discover`

1. **Entradas:** vetores NMI/RESET/IRQ ($FFFA-$FFFF do banco fixo), entradas do arquivo de dicas e destinos observados em traces.
2. **Worklist:** para cada `Loc`, decodifica linearmente até um terminador (branch, `JMP`, `JSR`, `RTS`, `RTI`, `BRK`). Branches e `JMP` adicionam o destino, e branch condicional adiciona também o fallthrough. `JSR` adiciona o destino e a continuação, a menos que a dica marque a função como "não retorna".
3. **Saltos indiretos:** `JMP (xxxx)` fica registrado como `Unresolved`. Um detector de padrões procura os dois idiomas clássicos:
   - `LDA tab+1,X / PHA / LDA tab,X / PHA / RTS` (truque do RTS);
   - `LDA tab,X / STA ptr / LDA tab+1,X / STA ptr+1 / JMP (ptr)`.

   Cada candidato é validado: todo ponteiro deve cair no ROM e decodificar uma instrução válida. Os resultados entram com `Evidence::Heuristic`, para revisão.
4. **Merge com o trace:** a evidência é `Static | Trace | Hint`. Se um trace executou um offset no meio de uma instrução decodificada estaticamente, isso é um **conflito de sobreposição**: vai para o relatório e não é resolvido sozinho.
5. **CFG** (`petgraph::DiGraph`): blocos básicos divididos em cada alvo de salto, com arestas `Fall | Taken | Jump | Call | Indirect(Resolved|Unresolved)`.
6. **Funções:** alvos de `JSR` viram funções. Uma função é marcada `stack_clean` se não faz `TSX/TXS`, não lê a página $01xx, não tem push/pull desbalanceado e não usa o truque do RTS.

O relatório final lista cobertura (% dos bytes do PRG classificados como código, dado ou desconhecido), saltos não resolvidos, sobreposições e heurísticas a revisar.

**Como o trace é gerado:** rodar o jogo num emulador de NES com registro de execução (por exemplo o Code/Data Logger do FCEUX, ou scripts no Mesen; confira as versões atuais) e gravar cada endereço executado, o banco ativo e o destino de cada salto indireto. Quanto mais do jogo for percorrido (fases, menus, chefes, game over), mais completo fica o mapa.

### 6.2 `ir`: passes

1. **Classificação de regiões:** endereços constantes viram `Region` conhecida. Espelhos da RAM ($0800-$1FFF) são normalizados. Acessos de endereço dinâmico (`(zp),Y`) viram `bus_read/bus_write` genéricos.
2. **Classificação de pilha:** funções `stack_clean` ganham `call/ret` nativos do SM83. As demais usam **pilha emulada** (seção 6.3).
3. **Liveness de flags** (análise backward, conjuntos em `Flags`): `live_out(bloco) = ∪ live_in(sucessores)`, em ponto fixo. Para chamadas, o chamador pode usar uma flag que a função deixou (por exemplo, carry como valor de retorno). Por isso o `live_out` de um `Ret` é a união dos `live_in` de todos os pontos de retorno, o que exige ponto fixo interprocedural. Depois do passo, `Inst::live = defs ∩ live_out`.
4. **Fusão produtor→consumidor:** se uma instrução produz N e o `BMI/BPL` seguinte é o único consumidor, a flag N nunca é materializada e o desvio testa o sinal do valor direto. Vale também para Z (`LDA` seguido de `BEQ`).
5. **Reconhecimento de idiomas:** o loop de espera de VBlank (`BIT $2002 / BPL`) vira um `halt` até a interrupção.

Manter um **interpretador da IR** (`ir::interp`) como modelo de referência para os testes.

### 6.3 `sm83`: backend

**Registradores**

| 6502 | SM83 | Observação |
|---|---|---|
| A | A | |
| X, Y | B, C | |
| S | D | só o byte baixo; a página é fixa |
| temporário | E, HL | HL monta endereços indexados |

**Memória**

| NES | GBC | Observação |
|---|---|---|
| $0000-$07FF (RAM) | $C000-$C7FF | alinhado: só o byte alto muda, então `abs,X` vira `ld h,HIGH(base)` / `ld l,b` |
| $2000-$3FFF (PPU) | chamadas ao shim | |
| $4000-$4017 | chamadas ao shim | |
| PRG ROM | cópia nos bancos do GBC | leituras como dados |

O alinhamento de página é o que mantém `LDA tab,X` curto. Variáveis muito usadas da zero page podem migrar para HRAM (`ldh`, mais curto e rápido) depois, com base em perfil.

**Polaridade do carry.** O `SBC` do 6502 usa carry como "não houve empréstimo", e o SM83 usa carry como "empréstimo". O `CMP` também é invertido: o 6502 liga C se `A ≥ M`, o SM83 liga C se `A < M`. Em vez de inserir `ccf` toda vez, o backend rastreia `CarryPolarity::{Normal, Inverted}` por valor, e o consumidor escolhe `jr c` ou `jr nc` conforme a polaridade.

**Outras flags**

- **V:** não existe no SM83. Só é computada (por análise de sinais) quando um `BVS/BVC` ou `PHP` a consome.
- **N:** vira teste do bit 7 quando necessário.
- **D:** ignorada, pois o 2A03 do NES não tem modo decimal.

**Pilha dupla.** `call/ret` nativos para funções limpas, e uma pilha emulada em WRAM para `PHA/PLA/PHP/PLP` e para funções que mexem na pilha. O SM83 só empilha pares de registradores de 16 bits, então a pilha emulada opera byte a byte, e guarda endereços **do NES**.

**Emissão e peephole.** O backend gera uma lista de `SmInst`, cada uma com `size()` e `cycles()` conhecidos. O peephole remove `ld a,a`, cargas redundantes e saltos para saltos. A primeira versão emite texto RGBDS e só usa `jr` quando a distância (que dá para calcular) cabe em ±127 bytes. Mais tarde dá para ter um codificador próprio.

### 6.4 `layout`

- **Cartucho:** MBC5 (até 8 MB), o que dá muito espaço, já que o código traduzido incha.
- **Banco 0 (fixo):** runtime, dispatcher, interpretador, trampolins.
- **Empacotamento:** a unidade de colocação é a função (ou grupo de blocos fortemente conectados), agrupada por afinidade no grafo de chamadas. Funções maiores que 16 KB são divididas em limites de bloco.
- **Chamadas entre bancos:** trampolim `far_call` no banco 0, com banco e endereço inline, que troca o banco e restaura depois.
- **Afinidade de dados:** tabelas lidas por `LDA tab,X` são copiadas para o **mesmo banco** da função que as lê, duplicadas se necessário. Só um banco fica visível por vez em $4000-$7FFF, e ROM é barata.
- **Tabela do dispatcher:** mapeia `(banco NES, endereço NES)` para `(banco GBC, endereço GBC)`. Só entram os alvos possíveis de salto indireto: funções, tabelas de salto e entradas marcadas.

## 7. Runtime (assembly) e shims

- **Boot:** liga o modo duplo (`KEY1` em $FF4D + `stop`), configura a LCD, mapeia a RAM do NES e chama o RESET traduzido.
- **NMI → VBlank:** a interrupção de VBlank do GBC chama o NMI traduzido. Antes, copia o OAM sombra e aplica a fila de escritas de vídeo.
- **Dispatcher:** consulta a tabela. Se falhar, entra no interpretador. Isso também resolve o `RTS` usado como salto, pois a pilha guarda endereços do NES.
- **Interpretador 6502 de reserva:** usa `bus_read/bus_write`, registra `(banco, pc)` no log de falhas e devolve o controle assim que encontra um endereço presente na tabela. Cobre código automodificável e código executado a partir da RAM. É lento, mas garante que o jogo não quebre, e o log de falhas mostra o que ainda falta traduzir.
- **Shim da PPU:** as escritas em $2006/$2007 viram uma fila de comandos aplicados na janela segura. Conversões:
  - **tiles:** 2bpp planar do NES para 2bpp intercalado do GBC (um byte de cada plano por linha);
  - **atributos:** paleta por bloco de 2×2 tiles → atributo por tile na VRAM bank 1;
  - **paletas:** índice de cor do NES → RGB555 por tabela de 64 entradas → BCPS/BCPD e OCPS/OCPD;
  - **scroll:** $2005 → SCX/SCY, com redesenho de colunas quando cruza as telas (o GBC tem um só mapa de 32×32);
  - **$2002:** bit de VBlank derivado de LY; sprite 0 hit emulado com a interrupção LYC na linha indicada pela dica.
- **Shim do áudio:** pulso 1 e 2 → CH1 e CH2, triângulo → CH3 (onda), ruído → CH4. Os períodos passam por tabela de conversão. DPCM não tem equivalente direto e vira decisão por jogo.
- **Sprites:** o GBC tem 40 no total (contra 64) e 10 por linha (contra 8). Cenas acima de 40 sprites exigem política de corte por prioridade.
- **Interrupções de mapper:** contadores de scanline (como o do MMC3) mapeiam para LYC/STAT, caso a caso.

## 8. Entradas e CLI

Formato das dicas (`hints.toml`):

```toml
[rom]
sha1 = "..."
mapper = "uxrom"

[[jumptable]]
at = "3:$C123"        # banco:endereço
entries = 12
kind = "rts_trick"    # ou "ptr_indirect"

[[data]]
range = "7:$A400-$A7FF"

[[entry]]
at = "3:$D8A0"

[[no_return]]
fn = "7:$C050"

[video]
sprite0_line = 32
```

Subcomandos:

- `analyze`: descoberta de código e relatório de cobertura.
- `build`: gera o `.gbc` ou um patch `.bps` (para distribuir sem incluir o ROM).
- `difftest`: teste diferencial contra um emulador de NES.
- `explain <loc>`: mostra 6502 → IR → SM83 de um endereço, útil para depurar.

## 9. Verificação

1. **Exaustivo por instrução:** para cada opcode, valores possíveis de A, operando e carry de entrada (256 × 256 × 2 = 131 mil casos por operação) são rodados em dois caminhos: o modelo de referência do 6502 e o código SM83 gerado, executado em `sm83::sim` (um simulador mínimo). Resultado e flags precisam bater.
2. **IR vs referência:** `proptest` compara o interpretador da IR com o modelo do 6502 em sequências aleatórias.
3. **Teste de ponta a ponta sem vídeo:** traduzir o `nestest.nes`, que testa a CPU e tem um modo automático sem PPU, e conferir o código de resultado gravado em $02/$03 (confirmar na documentação do ROM).
4. **Diferencial por jogo:** a interface `Machine` abstrai um emulador (`step_frame`, `ram()`, `write_log()`). Dá para começar com núcleos via libretro, comparando a RAM do jogo a cada quadro. O log de escritas na PPU e no áudio exige um emulador modificado. As entradas vêm de um movie reproduzido nos dois lados.
5. **Snapshots** (`insta`) do CFG, da IR e do assembly de funções-chave, para pegar regressões.

## 10. Marcos

| # | Entrega |
|---|---|
| M0 | `ines` e `mos6502`: decodificador validado (NROM) |
| M1 | `discover` estático + relatório de cobertura |
| M2 | IR, lowering e liveness de flags |
| M3 | Backend e runtime mínimo: `nestest` passando no modo automático |
| M4 | Shim de PPU básico (tiles, nametable, paletas) |
| M5 | Sprites/OAM e áudio |
| M6 | Mappers com banco (UxROM, MMC1) |
| M7 | Traces, dispatcher e interpretador de reserva |
| M8 | Laço do `difftest`; ajustes por jogo |

## 11. Riscos

- **Vídeo é a parte mais cara.** Jogos com scroll em duas direções, efeitos no meio do quadro ou mappers com IRQ (MMC3) exigem trabalho de shim por jogo.
- **Tamanho e velocidade do código.** O fator de expansão do código é uma incógnita até o M3. Medir cedo. Mesmo no modo duplo do GBC, jogos mais pesados podem ficar abaixo da velocidade original.
- **Cycle accuracy.** Jogos que dependem de temporização exata exigem tratamento manual por jogo.
- **Mappers.** Cada mapper novo exige ajustes na descoberta de código e no layout.
