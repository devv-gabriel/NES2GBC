# Máquina semântica — etapa 15

Estado atual do projeto (versão 0.6.0, fonte única em
`[workspace.package]` do `Cargo.toml`). Quatro frentes integradas,
mais Sobre/Manual na GUI. Não é 100%: cor exata só o CGB-001
confirma, buracos da pista e progressão de fase seguem pendentes de
prova no hardware, SameBoy/BGB não testados.

## Cor e mapa

- Defeito de atributo dependente de fase corrigido: atributo/paleta
  sujos da troca de cena não são mais descartados na apresentação
  (o mapa ANTARCTICA recupera o continente laranja).
- Cena estática sem faixa usa corte centrado (mapa centrado, sem
  esmagar); laterais do mapa seguem cortadas e SOUTHPOLE segue
  pequeno — perdas declaradas da geometria 256×240→160×144.
- Paleta `viva-lcd`/`fiel` refinada pelo ótimo perceptual no PC:
  ΔE médio 9,94→8,69 nas 64 cores, medido contra a referência NES
  declarada — não contra o LCD do CGB-001, que é quem confirma a
  cor exata no reteste.
- Partida a **60,43 quadros de lógica/s** (PyBoy CGB, método
  reproduzível: 600 quadros de lógica em 593 quadros GBC; etapa 13
  media 588 = 60,95/s no mesmo método — a correção custa 5 quadros
  e segue acima dos 60,1/s do NES). Soak de 36.000 quadros GBC sem
  congelar, lógica avançando até o fim e Start recuperando.
  Diferencial longo revalidado: **32.400 quadros, 0 divergências**.
  Suíte: **150/150** (`cargo test --release --workspace`).

## Rede neural: traces reais, 13 frentes, laço fechado

Detalhes e tabelas em
[`rede-neural-curriculo.md`](rede-neural-curriculo.md). Resumo
honesto:

- Corpus de traces reais do oráculo com held-out
  leave-one-ROM-out: o corpus sintético da etapa 14 **não transfere**
  para ROM real (≈0% em várias frentes); trace transfere bem em
  saltos/câmera/áudio/código nas sintéticas, mas o Antarctic fora
  do treino é bem mais difícil (código 54,7%) e `rotinas` LORO é
  fraco (5,5%, contra 62,8% da regra).
- 13 frentes no perfil (7 da etapa 14 + `ilegais`, `mapper_irq`,
  `camera_jogador`, `audio_detalhe`, `sram_bateria`, `especiais`),
  todas desligadas por padrão. **Classificar não é materializar**:
  as frentes novas são triagem — MMC3/IRQ, câmera do jogador,
  DMC/partitura e SRAM com bateria continuam sem materialização.
- Laço fechado divergência→contraexemplo com recompensa
  lexicográfica equivalência > ciclos > tamanho; quem prova
  equivalência continua sendo o diferencial, não a rede.
- Autotreino por ROM junto do perfil (`rede
  treinar|estado|exportar|importar`, estado local versionado por
  CRC, 100% local) e relato de problema (`relato
  registrar|listar|estado`, 9 categorias), com painel e botão na
  GUI. Precisão abaixo da regra determinística desliga a frente e
  declara a volta ao determinístico. Nenhuma frente ligada muda a
  ROM sem porta de prova determinística.

## GUI

Painel rede neural desta ROM, botão Relatar problema nesta ROM,
Sobre (versão/desenvolvedor/e-mail/repositório/licença/origem) e
Manual embutido, nos três idiomas (227/227 textos conferidos em
pt/en/es). A GUI confere a versão do núcleo ao abrir.

## Origem do código

Código próprio; núcleo Rust sem dependências externas (só crates do
workspace); rede neural própria e local; GUI em Qt 6
(Core/Gui/Widgets, LGPL v3 do Qt, biblioteca ligada). NESdev Wiki e
Pan Docs consultados como referência de hardware, sem cópia de
código; PyBoy/FCEUX só ferramentas de teste fora do produto.
Licença do projeto: GNU GPL v3 (GPL-3.0-only). Desenvolvedor:
Gabriel Santos (dev.os@outlook.com),
<https://github.com/devv-gabriel/NES2GBC>.
