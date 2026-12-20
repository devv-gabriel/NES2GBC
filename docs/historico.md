# Histórico de versões

O que cada versão provou — e o que ficou aberto. Números são os
medidos na época, com o método declarado nos relatórios de cada
rodada. A virada de arquitetura é a proposta de Gabriel em
19/12/2026: abandonar a tradução código por código e construir as
duas máquinas semânticas no PC.

## Era opcode a opcode (0.1–0.5.5)

Tradutor e CLI em Rust puro, GUI Qt 6 em C++, ROM gerada em SM83
nativo traduzido instrução a instrução com runtime/shim genérico.

- **0.1–0.3.x** — fundação: parser iNES/NES 2.0, decodificador dos
  151 opcodes, descoberta de código/CFG/cobertura para mapper 0, IR
  com flags explícitas e interpretador de referência, backend SM83
  multi-banco MBC5, shim de PPU/joypad, GUI `.nes` → `.gbc`.
  Primeiras ROMs do Antarctic Adventure: tela preta, branca, só
  linhas no emulador externo — o simulador próprio, permissivo
  demais, escondia os defeitos atrás de testes verdes.
- **0.4.x** — GUI compilando no Windows de Gabriel (Qt MinGW),
  primeira ROM gerada por ele; auditoria estrutural expôs falta de
  modelo de ciclos, despachante sem espelho NROM-128 e apresentação
  errada. Gabriel definiu: classificar cada parte do ROM e
  reescrever semanticamente para o GBC, sem permissividade.
- **0.5.0** — título e partida reconhecíveis no simulador próprio;
  **congelava no PyBoy** e trocava vermelho/azul. Não usar.
- **0.5.1** — correções com causa raiz (tabela de salto não seguida,
  paleta RGB555 invertida, leitura de ROM com troca de banco, OAM
  DMA); validada no PyBoy sem congelar. Partida ~35/s no simulador.
- **0.5.2** — HUD do topo pela camada Window do GBC, atualizando na
  partida; soak de 10 min no PyBoy.
- **0.5.3** — rodada só de desempenho: título ~62/s, partida ~22/s
  no PyBoy. Gabriel: ainda muito lento, gráficos e som por
  converter.
- **0.5.4** — desempenho isolado (estado em registradores, flags
  preguiçosas com prova): partida ~34/s. Não entregue separada;
  integrada na 0.5.5.
- **0.5.5** — gráficos + som + desempenho numa versão só: HUD e logo
  inteiros por faixa Window comprimida 256→160, som convertido da
  APU para os canais do GBC (música da partida de muda a tocando na
  captura), título ~60/s e partida ~33–36/s (32,3/s em carga fixa),
  suíte 74/74, soak de 10 min. Gabriel julgou: "muito ruim, caminho
  errado" — e propôs a máquina semântica. Ele tinha razão: o
  diagnóstico técnico confirmou os cinco problemas estruturais do
  opcode a opcode (significado espalhado, apresentação-remendo,
  temporização implícita, desempenho simulando a CPU, correção sem
  oráculo).

## Era máquina semântica (etapas 1–6)

- **Desenho + medição** — arquitetura do sistema único no PC;
  interpretador 6502 em SM83 medido a 15,5% da CPU do NES,
  descartando emulador dentro do GBC por número; protótipo de
  elevação da rotina de NMI inteira com diferencial de 2.570 casos
  e 0 divergências.
- **Etapa 1** — oráculo NES fiel no PC (CPU+PPU+APU), ~691 quadros/s
  no jogo de referência, validado contra o FCEUX com limite
  declarado (4 bytes de RAM diferentes no quadro 300; divergência
  tardia não separada).
- **Etapa 2** — IR semântica do jogo inteiro: 4.180 instruções em
  1.401 blocos, cobertura declarada, diferencial IR × oráculo de
  1.800 quadros com 0 divergências.
- **Etapa 3** — máquina semântica do GBC (capacidades com custo) +
  rebaixador IR→SM83: primeira ROM pelo caminho novo, partida
  32,3 → **44,9/s** (+39%) na mesma carga, código gerado menor,
  suíte 108/108. Gabriel testou: melhorou muito; gráficos, som sem
  sincronia e fluidez ainda estranhos.
- **Etapa 4** — desempenho guiado pelo custo por quadro e causa
  raiz dos três sintomas medida: fluidez = lógica a 47,5/s contra
  tela a 59,7/s (~26% de telas repetidas); som a ~79% do andamento
  porque o driver avança por quadro de lógica; faixa preta
  intermitente na pista corrigida (170/948 → 0/952). ROM
  `ANTARCTIC.GBC` preparada para o GB Pro+ REV.H.
- **Etapa 5** — tick de áudio desacoplado da lógica com prova de
  reentrância/supressão (andamento de volta a ~99%), barra preta do
  mapa corrigida na causa, rodada gráfica integrada (ISR de VBlank
  reordenada pelo prazo, HUD legível por compressão 28→20):
  partida 48,4/s, suíte 109/109. **Teste em hardware real** por
  Gabriel (CGB-001 kiwi + GB Pro+ REV.H, vídeo): boot, título, menu,
  mapa e partida provados no aparelho; HUD ausente e título/menu
  degradados no hardware, defeitos que o emulador não mostrava.
- **Etapa 6** — correção pelo vídeo: causa raiz do HUD (histerese
  lendo a variável errada, fase do split no hardware), título
  recomposto completo em 144 px (Konami®, logo, © 1985 KONAMI,
  menu com cursor), variante D de política como ROM separada para
  comparação. Partida **49,4/s**, suíte 109/109, soak sem congelar.
  **Aguardando reteste no hardware** para fechar HUD/título/placar
  no aparelho.

## Aberto

60,1/s na partida e fluidez sem telas repetidas; política
256×240→160×144 definitiva (escolha de Gabriel com capturas);
mappers além do 0 (UxROM/MMC1, depois MMC3); SameBoy; segundo jogo
para provar generalização; GUI compilada no Windows a cada rodada.
Nenhuma versão até aqui é declarada 100%.
