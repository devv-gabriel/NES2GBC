# Documentação do nes2gbc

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
  evolução 32→49 quadros/s.

## Projeto

- [`historico.md`](historico.md) — versões 0.1–0.5.5 (opcode a
  opcode) e etapas 1–6 da máquina semântica, com o que cada uma
  provou e o que ficou aberto.
- [`faq-limitacoes.md`](faq-limitacoes.md) — perguntas frequentes e
  limites declarados (mappers, geometria, som, precisão).
- [`desenvolvimento.md`](desenvolvimento.md) — como desenvolver:
  crates, testes, convenções em pt-BR, como medir e como entregar.
- [`referencias.md`](referencias.md) — referências de hardware
  (NESdev, Pan Docs) e projetos relacionados.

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
