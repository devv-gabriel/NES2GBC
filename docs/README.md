# Documentação do nes2gbc

[Português](README.md) | [English](en/README.md) | [Español](es/README.md)

Índice da documentação. Os números citados vêm dos relatórios de
medição de cada etapa; onde houver divergência entre documentos
antigos e novos, vale o mais recente, com o método declarado.

## Comece por aqui

- [`../README.md`](../README.md) — o que é, estado medido, como
  compilar (Windows/Linux), GUI, CLI e teste no flashcart.

## Arquitetura

- [`arquitetura-maquina-semantica.md`](arquitetura-maquina-semantica.md)
  — as duas máquinas semânticas, o intermediário, a conversa de
  custo/capacidade e o rebaixador. É o documento central.
- [`maquina-semantica.md`](maquina-semantica.md) — documento de
  desenho original da proposta (diagnóstico do opcode a opcode,
  medição do interpretador, plano em etapas e riscos).
- [`ir-semantica.md`](ir-semantica.md) — formato da representação
  intermediária, efeitos tipados, elevação e cobertura.
- [`oraculo-e-verificacao.md`](oraculo-e-verificacao.md) — oráculo
  NES fiel, validação contra FCEUX, diferencial quadro a quadro,
  PyBoy e hardware real.

## Subsistemas

- [`apresentacao-grafica.md`](apresentacao-grafica.md) — geometria
  256×240→160×144, faixa Window comprimida, ISR de VBlank, sprites,
  políticas de corte/compressão e o que o vídeo de hardware provou.
- [`som.md`](som.md) — conversão canal a canal da APU para o GBC e o
  tick de áudio desacoplado da lógica.
- [`desempenho.md`](desempenho.md) — orçamento de ciclos, a medição
  que descartou emulador dentro do GBC, método de carga fixa e a
  evolução de desempenho e o gargalo de distribuição da etapa 7.

## Projeto

- [`historico.md`](historico.md) — versões 0.1–0.5.5 (opcode a
  opcode) e etapas 1–10 da máquina semântica, com o que cada uma
  provou e o que ficou aberto.
- [`faq-limitacoes.md`](faq-limitacoes.md) — perguntas frequentes e
  limites declarados (mappers, geometria, som, precisão).
- [`desenvolvimento.md`](desenvolvimento.md) — como desenvolver:
  crates, testes, convenções em pt-BR, como medir e como entregar.
- [`referencias.md`](referencias.md) — referências de hardware
  (NESdev, Pan Docs) e projetos relacionados.
- [`perfis.md`](perfis.md) — perfis de configuração (etapa 9): formato
  `.perfil`, chaves e valores, precedência (padrão → mapper → jogo
  por CRC32 → escolhido → `--ajuste`), comandos e erros.

## Relatórios de etapa (registro medido)

- [`maquina-semantica-etapas-1-2.md`](maquina-semantica-etapas-1-2.md)
  — oráculo fiel e IR do jogo inteiro.
- [`maquina-semantica-etapa-3.md`](maquina-semantica-etapa-3.md) —
  máquina GBC, rebaixador e a primeira ROM pelo caminho novo.
- [`maquina-semantica-etapa-5.md`](maquina-semantica-etapa-5.md) —
  tick de áudio desacoplado e barra do mapa.
- [`maquina-semantica-etapa-5-graficos.md`](maquina-semantica-etapa-5-graficos.md)
  — rodada gráfica integrada.
- [`maquina-semantica-etapa-6.md`](maquina-semantica-etapa-6.md) —
  correção pelo vídeo de hardware real (HUD/título).
- [`maquina-semantica-etapa-7.md`](maquina-semantica-etapa-7.md) —
  desempenho, gargalo em ciclos T e diferencial longo de 32.400
  quadros.
- [`maquina-semantica-etapa-8.md`](maquina-semantica-etapa-8.md) —
  mappers UxROM/CNROM gerando `.gbc` provado com ROMs sintéticas,
  MMC1 em oráculo/IR sem `.gbc`, Antarctic revalidado sem regressão.
- [`maquina-semantica-etapa-9.md`](maquina-semantica-etapa-9.md) —
  perfis de configuração em camadas e três idiomas (pt/en/es) em
  README, documentação, GUI e site; Antarctic byte-idêntico à etapa 8.
- [`maquina-semantica-etapa-10.md`](maquina-semantica-etapa-10.md) —
  rodada de perfeição do Antarctic: investigação de regressão
  5/6/8/9, fusão de laços em bloco, cache de grupo da faixa HUD,
  rede neural local com porta de prova e latência de controle.
- [`maquina-semantica-etapa-11.md`](maquina-semantica-etapa-11.md) —
  perfeição do Antarctic fechando os quatro sintomas: partida a
  61,05/s no método reproduzível, soak corrigido (truque
  PLA/PLA/RTS), fusões multi-bloco com equivalência 164/164, OAM
  incremental exato e faixa adiada sob backlog.
- [`maquina-semantica-etapa-12.md`](maquina-semantica-etapa-12.md) —
  legibilidade e redimensionamento automático: detecção
  provado/provável/recusado, refluxo de campos sem esmagar,
  REST/SPEED/km legíveis, título em duas linhas, partida a 60,84/s,
  faixa-comprimida byte-idêntica à etapa 11, rede neural
  classificadora com ganho medido zero e GUI refinada.
- [`maquina-semantica-etapa-13.md`](maquina-semantica-etapa-13.md) —
  cores corretas no LCD real: paleta viva-lcd/fiel/legada por
  perfil, ênfase/cinza do $2001 genéricos, rede neural de cor com
  held-out e porta de prova (desligada por padrão).
- [`maquina-semantica-etapa-15.md`](maquina-semantica-etapa-15.md) —
  estado atual: cor/mapa corrigidos (ΔE 9,94→8,69, partida
  60,43/s), traces reais, 13 frentes, laço fechado, autotreino por
  ROM, relato na GUI e Sobre/Manual.
- [`rede-neural-curriculo.md`](rede-neural-curriculo.md) — etapas
  14–15: programa de treino da rede pelo currículo completo, sete
  frentes medidas em held-out por família, matriz de cobertura
  honesta, traces reais leave-one-ROM-out, 13 frentes, laço
  fechado, autotreino e relato; chaves `rede.<frente>` do perfil.

A etapa 4 (desempenho guiado por custo e causa dos três sintomas)
está resumida em [`historico.md`](historico.md) e
[`desempenho.md`](desempenho.md); o relatório completo dela ficou no
pacote de entrega da etapa.

## Documentos históricos

- [`arquitetura.md`](arquitetura.md) — desenho original do tradutor
  opcode a opcode (0.1–0.5.5). Mantido como registro; **não**
  descreve a arquitetura atual.

## Licença

O nes2gbc é licenciado sob a GNU GPL v3 (GPL-3.0-only); o texto
completo está no arquivo `LICENSE` na raiz do projeto.

Desenvolvedor: Gabriel Santos (dev.os@outlook.com), versão 0.6.0 (etapa 15) — <https://github.com/devv-gabriel/NES2GBC>. Código próprio; núcleo Rust sem dependências externas; GUI em Qt 6 (LGPL v3 do Qt); NESdev Wiki e Pan Docs só como referência de hardware. A aba Sobre da GUI declara o mesmo.
