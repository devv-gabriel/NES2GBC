# Etapa 9 — perfis de configuração e três idiomas

Pedido de Gabriel: a máquina semântica precisa de perfil de
configuração, porque uma configuração de ROM pode não funcionar em
outra — perfil é o que torna a máquina genérica e funcional para
diversas fontes, bem otimizada. Depois: inglês e espanhol na
documentação, README, GUI e site, com português principal.

## Perfis

- Crate novo `perfil`: padrão genérico → mapper (0/1/2/3) → jogo por
  CRC32 → perfil escolhido → `--ajuste chave=valor`. O Antarctic
  Adventure virou perfil explícito (espelhamento vertical pela placa
  KONAMI-NROM-128); a exceção que vivia duplicada no oráculo e no
  gerador morreu.
- Formato `.perfil` texto editável, sem dependência nova, validação
  com erro claro em pt-BR e número da linha. Formato completo em
  [perfis.md](perfis.md); arquivos embutidos em `perfis/`.
- Controla: espelhamento, política de tela, faixa/HUD, tick de som
  desacoplado, tetos de fila de NMI e de ticks de áudio, quadros de
  trace da descoberta e limites declarados. Decisão reconhecida sem
  materialização no runtime (`tela.politica = corte/camera`,
  `apresentacao.faixa_hud = nao`, tick ligado sem prova na IR) recusa
  com o motivo — nunca é ignorada em silêncio.
- CLI: `--perfil <nome|arquivo>`, `--ajuste chave=valor`,
  `perfil <rom>` (detectado + origem de cada decisão),
  `perfil exportar <rom> <saida.perfil>`, `--idioma pt|en|es` para
  ajuda e comando perfil. GUI: seletor de perfil, ver detectado,
  exportar/importar arquivo.
- Otimização: perfil resolve no PC e vira constante na ROM; nada é
  interpretado no GBC. Sem perfil informado, a ROM do Antarctic é
  **byte-idêntica** à da etapa 8 (SHA-256
  `04dd29dbca299c87b567bce5a562c15795aced4a307610afdfe3f9c6994d284c`),
  logo o desempenho medido não regride: 45,94 quadros/s pelo método
  reproduzível da etapa 7/8; no simulador interno, 45,70/s na mesma
  carga de 600 quadros de lógica.

## Três idiomas

Português principal; inglês e espanhol em `README.en.md` /
`README.es.md`, `docs/en/` e `docs/es/` com índices próprios, site
único com alternância pt/en/es e GUI com seletor de idioma
(preferência lembrada). Números e limites idênticos nos três;
código e comentários seguem em pt-BR. O relatório de conversão do
núcleo segue em pt-BR nesta etapa, declarado nas três línguas.

## Validação

- Suíte completa verde: 121/121 testes.
- Diferencial longo reexecutado: 32.400 quadros, 0 divergências.
- Perfis testados com ROMs sintéticas UxROM/CNROM e Antarctic;
  ajuste de teto muda a constante na ROM; recusas claras testadas.
- GUI não compilou neste ambiente (sem Qt6); revisão manual feita.
  Compilação no Windows (Qt 6.12.1 MinGW) é o que falta confirmar.

## Limites honestos

Não é 60,1/s nem 100%. Políticas de tela corte/câmera e desligar a
faixa são reconhecidas no formato, ainda sem materialização. MMC1
segue sem ROM gerada. Hardware real e SameBoy não retestados nesta
etapa.
