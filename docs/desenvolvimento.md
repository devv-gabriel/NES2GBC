# Guia de desenvolvimento

## Princípios

1. **Precisão não é negociável.** 8 bits para 8 bits: flags, modos
   de endereçamento e efeitos colaterais exatos, ou a otimização não
   entra. Flags preguiçosas e alocação só onde há prova de exatidão.
2. **Significado antes de forma.** Nada de tradução código por
   código como caminho principal: o jogo é elevado para a IR
   semântica e rebaixado para o hardware alvo.
3. **Medir antes de afirmar.** Desempenho em carga fixa nomeada,
   som por captura, gráfico por captura comparativa, correção por
   diferencial. Estimativa de modelo não é medição.
4. **Limite declarado vale mais que recurso escondido.** Cobertura,
   perdas de política e o que não foi testado vão no relatório da
   rodada, em número.
5. **Hardware real manda.** Emulador aprovando não aprova
   apresentação; o vídeo no CGB-001 já pegou defeito que o PyBoy
   não mostrava.

## Organização do código

Workspace Cargo (edição 2021), Rust puro sem dependências externas,
nomes/comentários/documentação em **pt-BR** (identificadores sem
acento; comentários e textos com acento normal). GUI Qt 6 em C++.

| Crate | Papel |
|---|---|
| `crates/ines` | parser iNES/NES 2.0, cabeçalho × placa |
| `crates/mos6502` | tabela e decodificador dos 151 opcodes oficiais |
| `crates/descobrir` | descoberta estática, CFG, cobertura, tabelas de salto |
| `crates/ir` | IR antiga (opcode) e interpretador de referência |
| `crates/semantica` | oráculo NES fiel, IR semântica, interpretador da IR, máquina GBC |
| `crates/gerar` | rebaixador IR→SM83, tradutor antigo, runtime, layout MBC5 |
| `crates/sm83` | simulador SM83 de verificação |
| `crates/cli` | binário `nes2gbc` |
| `interface-qt` | GUI Qt 6 (casca; chama o núcleo ao lado) |

## Compilar e testar

```bash
cargo test --workspace          # suíte completa (150 testes na etapa 15)
cargo build --release
./ferramentas/compilar-tudo.sh  # núcleo + GUI em dist/ (Linux)
```

Windows: feche a GUI antes e rode
`powershell -ExecutionPolicy Bypass -File .\ferramentas\compilar-tudo.ps1 -QtPrefixo C:\Qt\6.12.1\mingw_64`
— o script localiza as ferramentas, para na primeira falha e nunca
publica executável velho. Detalhes no [`../README.md`](../README.md).

## Como validar uma mudança

Na ordem, sem pular camada:

1. `cargo test --workspace` verde, sem warnings novos.
2. Diferencial IR × oráculo no roteiro de referência (1.800
   quadros) quando a mudança toca elevação, oráculo ou rebaixador.
3. ROM no **PyBoy modo CGB**: título, Start, partida com direcional,
   HUD, captura de áudio, soak de 36.000 quadros sem congelar.
4. Desempenho pelo **método de carga fixa** (600 quadros de lógica
   desde o Start), comparado com o número anterior no mesmo método.
5. Mudança em apresentação/bancos/despacho: só fecha com teste em
   **hardware real** (CGB-001 + GB Pro+) ou declaração explícita de
   que aguarda esse teste.

## Como entregar uma rodada

- ROM de teste com nome curto para o flashcart (`ANTARCTIC.GBC`),
  checksums conferidos, sem ROM de jogo em pacote nenhum.
- Patch incremental aplicável sobre a árvore anterior, testado
  aplicando numa cópia limpa e rodando a suíte no resultado.
- ZIP de código-fonte auditado arquivo a arquivo: sem `.nes`,
  `.gbc`, `target/` nem binário solto; hashes conferidos.
- Relatório com números medidos (método nomeado), defeitos
  corrigidos com contagem antes/depois, limites honestos e o que
  falta provar. Nunca declarar 100% a partir de simulador, suíte
  verde ou captura de tela.

## Onde cada assunto mora

Arquitetura em [`arquitetura-maquina-semantica.md`](arquitetura-maquina-semantica.md),
IR em [`ir-semantica.md`](ir-semantica.md), verificação em
[`oraculo-e-verificacao.md`](oraculo-e-verificacao.md), gráficos em
[`apresentacao-grafica.md`](apresentacao-grafica.md), som em
[`som.md`](som.md), desempenho em [`desempenho.md`](desempenho.md),
histórico em [`historico.md`](historico.md). Referências de hardware
(NESdev Wiki, Pan Docs) em [`referencias.md`](referencias.md) — leia
o comportamento exato do registrador antes de modelar, e confira
contra o oráculo.
