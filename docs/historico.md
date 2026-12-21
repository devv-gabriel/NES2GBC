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
- **Etapa 7** — desempenho e diferencial longo: JSR/RTS nativo com
  conferência exata e fallback ao despachante (29,6 → 7,3
  entradas/quadro), `aplicar_oam` especializado, shims preservando
  BC/DE, escrita de VRAM e faixa mais baratas, cache de sprite 0.
  Trabalho interno 142.525 → 130.337 T/quadro; PyBoy pelo método
  reconstruído 801 → 780 quadros GBC para 600 de lógica (44,74 →
  45,94/s), título 59,73/s, 27,8% de telas repetidas. **Não fechou
  60,1/s**: gargalo é distribuição/stalls de transição (319/600
  intervalos acima do período; pior 3.710.124 T). Diferencial longo
  IR × oráculo: **32.400 quadros, 0 divergências**, 3.328 endereços
  executados e 100,0% elevados; LEVEL individual, fases avançadas,
  fim de fase, Game Over rotulado e pausa sem prova. Suíte 109/109,
  soak de 36.000 quadros GBC sem congelar. Sem reteste no hardware,
  sem SameBoy.

- **Etapa 8** — mappers com troca de banco: identidade por banco na
  descoberta/IR/trace/rebaixador; oráculo UxROM/CNROM/MMC1 com
  conflito de barramento e bancos no diferencial; runtime MBC5 com
  despachante por banco e CNROM com CHR pré-convertida via GDMA.
  **UxROM e CNROM geram `.gbc` provado** com ROMs sintéticas próprias
  (diferencial de 400 quadros com 0 divergências, troca visível no
  PyBoy CGB, soak de 36.000 quadros GBC sem congelar; CNROM a ~58,2
  quadros de lógica/s trocando CHR a cada 32 quadros). **MMC1
  parcial**: oráculo/descoberta/IR provados, `.gbc` recusado com erro
  claro. Antarctic revalidado idêntico à etapa 7 (780 quadros GBC
  para 600 de lógica, 45,94/s, mesma distribuição; áudio idêntico na
  mesma rota; soak sem congelar). Suíte 114/114. Versão 0.6.0. Sem
  reteste no hardware, sem SameBoy/BGB (indisponíveis no ambiente),
  nenhum jogo comercial UxROM/CNROM/MMC1 convertido.

- **Etapa 9** — perfis de configuração em camadas (padrão → mapper
  → jogo por CRC32 → escolhido → ajuste manual, arquivos `.perfil`
  editáveis, decisão sem materialização recusada com motivo) e três
  idiomas (pt principal, en, es) em README, documentação, GUI e
  site. Antarctic byte-idêntico à etapa 8 (45,94/s). Suíte 121/121.
  GUI ainda não compilada no Windows de Gabriel.

- **Etapa 10** — rodada de perfeição do Antarctic após Gabriel
  relatar regressão (gráfico, som lento/falhado, lentidão, controle
  demorado): investigação 5/6/8/9 sem regressão no emulador (8 e 9
  byte-idênticas); causa na fase cara sustentada (~295 mil T/quadro
  nos quadros 460–600 da carga). Fusão de laços em bloco (preencher/
  copiar VRAM e RAM, limiar medido de 64 bytes), cache de grupo da
  faixa HUD e rede neural local com porta de prova (ganho zero
  medido na conversão, desligada por padrão). Partida 780 → 737
  quadros GBC (**48,62/s**, 21,3% repetidas), título total 459 →
  440, suíte 125/125. **Não fechou 60,1/s nem 100%**; soak sem
  entrada para como na etapa 9; hardware e SameBoy/BGB seguem
  pendentes. Relatório em
  [`maquina-semantica-etapa-10.md`](maquina-semantica-etapa-10.md).

- **Etapa 11** — perfeição do Antarctic fechando os quatro
  sintomas da etapa 10 e o soak: espera de sprite 0 por
  equivalência, folha inline, JSR/RTS simples provado, fusões
  multi-bloco com guarda e reserva (equivalência 164/164), marcas
  finas de apresentação, OAM incremental exato, faixa adiada sob
  backlog e correção do vazamento de quadro nativo do truque
  `PLA/PLA/RTS` no NMI. Partida 737 → 587 quadros GBC
  (**61,05/s**, 4,6% repetidas, fase sustentada 130.204 T/quadro),
  soak de 36.000 quadros com e sem entrada avançando até o fim,
  suíte 126/126. **Não é 100%**: hardware e SameBoy/BGB pendentes,
  faixa comprimida segue deformando texto. Relatório em
  [`maquina-semantica-etapa-11.md`](maquina-semantica-etapa-11.md).

- **Etapa 12** — legibilidade e redimensionamento automático:
  detecção de HUD/logo/texto por amostras do oráculo com níveis
  provado/provável/recusado, refluxo de campos indivisíveis em
  tiles íntegros, REST/SPEED/km e barras legíveis, título em duas
  linhas, sintéticas UxROM/CNROM com HUD provando genericidade,
  classificador neural de padrões (held-out 100,0% contra 98,0% da
  regra, ganho de velocidade zero, 0 defeitos reais pela rede) e
  GUI Qt refinada. Partida 589 quadros GBC (**60,84/s**);
  `faixa-comprimida` reproduz a etapa 11 byte-idêntica. **Não é
  100%**: CGB-001 e SameBoy/BGB pendentes, SOUTHPOLE segue pequeno.
  Relatório em
  [`maquina-semantica-etapa-12.md`](maquina-semantica-etapa-12.md).

- **Etapa 13** — cores corretas no LCD real: Gabriel relatou cores
  incorretas no CGB-001 e a tabela antiga tinha matizes errados
  (azul $12 roxo, amarelo $38 esverdeado, branco 29/31, $20=$30),
  sem compensação do LCD reflexivo e ignorando ênfase/cinza do
  $2001. Nova chave `apresentacao.paleta` (viva-lcd padrão, fiel,
  legada), ênfase/cinza genéricos no runtime e rede neural de cor
  treinada com corpus de 3.072 pares (held-out ΔE 5,53 contra 6,99
  da determinística; porta aceita 36/64, ΔE da tabela 9,94→8,81;
  desligada por padrão). **Não é 100%**: cor exata só o CGB-001
  confirma. Relatório em
  [`maquina-semantica-etapa-13.md`](maquina-semantica-etapa-13.md).

- **Etapa 14** — currículo da rede neural: sete frentes medidas em
  held-out por família sobre corpus sintético (código/dado 97,1%,
  saltos 95,0%, flags 97,5%, HRAM 99,0%, rotinas 99,0%,
  câmera/HUD 98,0%, áudio 97,0%, todas acima da regra e desligadas
  por padrão), matriz de cobertura honesta e chaves `rede.<frente>`.
  ROM byte-idêntica à etapa 13; suíte 137/137. Detalhes em
  [`rede-neural-curriculo.md`](rede-neural-curriculo.md).

- **Etapa 15** — cor/mapa, traces reais e autotreino: defeito de
  atributo da troca de cena corrigido, mapa centrado, paleta
  refinada (ΔE 9,94→8,69), partida 60,43/s; rede com corpus de
  traces reais leave-one-ROM-out (sintético não transfere,
  `rotinas` LORO fraco), 13 frentes (classificar ≠ materializar),
  laço fechado, autotreino por ROM e relato de problema na GUI,
  mais Sobre/Manual. Suíte 150/150, diferencial longo 32.400/0
  revalidado. **Não é 100%**: cor exata, buracos e progressão só o
  CGB-001 confirma. Relatório em
  [`maquina-semantica-etapa-15.md`](maquina-semantica-etapa-15.md).

## Aberto

Política
256×240→160×144 definitiva (escolha de Gabriel com capturas);
rebaixamento do MMC1 e depois MMC3; jogo real UxROM/CNROM para
provar generalização além da sintética; SameBoy; GUI compilada no
Windows a cada rodada. Nenhuma versão até aqui é declarada 100%.
