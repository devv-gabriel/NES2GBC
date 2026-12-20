// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Mapa de memoria do runtime no GBC.
//!
//! A RAM do NES (2 KiB) fica em $C000-$C7FF: o endereco so muda no byte
//! alto, como previa a arquitetura. O estado da CPU 6502 e os sombreados
//! (shadows) da PPU ficam logo acima, fora do alcance do jogo.

pub const RAM_NES: u16 = 0xc000; // $0000-$07FF do NES
pub const ESTADO_A: u16 = 0xff82; // HRAM: ldh custa 12, ld absoluto 16
pub const ESTADO_X: u16 = 0xff83; // HRAM: ldh custa 12, ld absoluto 16
pub const ESTADO_Y: u16 = 0xff84; // HRAM: ldh custa 12, ld absoluto 16
pub const ESTADO_S: u16 = 0xff85; // HRAM: ldh custa 12, ld absoluto 16
pub const ESTADO_P: u16 = 0xff86; // HRAM: ldh custa 12, ld absoluto 16
pub const TEMP0: u16 = 0xff87; // HRAM: ldh custa 12, ld absoluto 16
pub const TEMP1: u16 = 0xff88; // HRAM: ldh custa 12, ld absoluto 16
pub const TEMP2: u16 = 0xff89; // HRAM: ldh custa 12, ld absoluto 16
pub const TEMP3: u16 = 0xff8a; // HRAM: ldh custa 12, ld absoluto 16
pub const BANCO_CODIGO: u16 = 0xff8b; // HRAM: ldh custa 12, ld absoluto 16 // banco MBC5 do codigo traduzido (1)
/// HRAM: fronteira de cabeca de laco usa ldh (12 ciclos). Bits0-5 =
/// NMIs pendentes (teto TETO_FILA_NMI); bit7 = tick de audio devido
/// e bit6 = dentro do tick (etapa 5, so com tick desacoplado). Um
/// byte so para a fronteira custar uma leitura quando nada pende.
pub const NMI_PENDENTE: u16 = 0xff80;
pub const PPU_CTRL: u16 = 0xc80b;
pub const PPU_MASCARA: u16 = 0xc80c;
pub const PPU_ESTADO: u16 = 0xff9a; // HRAM: leitura $2002 quente usa ldh; bit7 vblank travado ate ler
pub const PPU_ALTERNANCIA: u16 = 0xff9b; // HRAM: w toggle de $2005/$2006
pub const PPU_ENDERECO: u16 = 0xc80f; // u16, endereco VRAM do NES
pub const PPU_LEITURA: u16 = 0xc811; // buffer de leitura de $2007
pub const ROLAGEM_X: u16 = 0xc812;
pub const ROLAGEM_Y: u16 = 0xc813;
pub const OAM_ENDERECO: u16 = 0xc814;
pub const JOYPAD_ESTADO: u16 = 0xc815; // botoes no formato NES, 1=pressionado
pub const JOYPAD_DESLOCAMENTO: u16 = 0xc816; // registrador de deslocamento $4016
pub const JOYPAD_TRAVA: u16 = 0xc817;
pub const APU_ESTADO: u16 = 0xc818; // $4015 escrito pelo jogo
pub const VIDEO_SUJO: u16 = 0xc819; // nametable/paleta/OAM mudaram
pub const QUADRO: u16 = 0xc81a; // contador de quadros (u16)
pub const PALETA: u16 = 0xc820; // 32 bytes, indices de cor do NES
pub const OAM_NES: u16 = 0xc900; // 256 bytes
pub const REGISTROS_APU: u16 = 0xca00; // 32 bytes sombreados $4000-$401F

/// Sombra das nametables (4 KiB) no banco 2 da WRAM, em $D000-$DFFF.
/// O runtime troca o banco (FF70) so durante a aplicacao do video e a
/// escrita de $2007, e volta para o banco 1 em seguida.
pub const BANCO_WRAM_VIDEO: u8 = 2;
pub const NAMETABLES: u16 = 0xd000;

/// Bancos MBC5 da ROM gerada.
pub const BANCO_RUNTIME: u8 = 0;
pub const BANCO_CODIGO_ROM: u8 = 1;
pub const BANCO_PRG0: u8 = 2; // $8000-$BFFF do NES
pub const BANCO_PRG1: u8 = 3; // $C000-$FFFF do NES
pub const BANCO_CHR: u8 = 4; // CHR ROM (8 KiB na metade baixa; mais bancos se maior)

/// Variaveis de trabalho da aplicacao de video (WRAM fixa).
pub const VIDEO_MODO: u16 = 0xcb00; // 0=tiles, 1=atributos
pub const VIDEO_LINHA: u16 = 0xcb01;
pub const VIDEO_COLUNA: u16 = 0xcb02;
pub const VIDEO_X: u16 = 0xcb03;
pub const VIDEO_Y: u16 = 0xcb04;
pub const VIDEO_X0: u16 = 0xcb05;
pub const VIDEO_Y0: u16 = 0xcb06;
pub const VIDEO_DESTINO: u16 = 0xcb07; // u16
pub const VIDEO_TEMP: u16 = 0xcb09;
pub const VIDEO_TEMP2: u16 = 0xcb0a;

/// Variaveis do despachante multi-banco.
pub const DESP_RESTANTE: u16 = 0xcb10; // u16
pub const DESP_BANCO_TABELA: u16 = 0xcb12;
pub const DESP_SEGMENTO: u16 = 0xcb13; // u16
/// Rolagem total usada na copia da janela (base do split).
pub const ROLAGEM_BASE_X: u16 = 0xcb15; // u16
pub const ROLAGEM_BASE_Y: u16 = 0xcb17; // u16
pub const LCDC_SALVO: u16 = 0xcb19;
pub const VIDEO_FONTE: u16 = 0xcb1a; // u16
pub const VIDEO_RESTO: u16 = 0xcb1c;
pub const VIDEO_CACHE_ATRIBUTO: u16 = 0xcb1d;
pub const VIDEO_SUJO_ATUAL: u16 = 0xcb20;
pub const OAM_BUFFER_GBC: u16 = 0xcf00; // 160 bytes, fonte do DMA FF46 (fora do buffer da janela $CC00, que a copia sobrescreve)
pub const DMA_OAM_HRAM: u16 = 0xff90; // rotina de DMA copiada no boot
pub const JANELA_BUFFER: u16 = 0xcc00; // 1 KiB, fonte do GDMA da janela
pub const VBLANK_TOTAL: u16 = 0xcb21;
pub const PPU_T: u16 = 0xcb22; // registrador t do loopy (u16)
pub const PPU_X_FINO: u16 = 0xcb24; // x fino do loopy (3 bits)
/// Atributos da janela: 1 KiB no banco 3 da WRAM ($D000). Nao cabe na
/// WRAM fixa: $CE00 so tem 512 bytes ate $D000 e o transbordo escrevia
/// dentro da sombra das nametables (banco 2), apagando o que o jogo
/// tinha desenhado (logo do Antarctic Adventure).
pub const BANCO_WRAM_ATRIBUTOS: u8 = 3;
pub const JANELA_ATRIBUTOS: u16 = 0xd000;
pub const VIDEO_ULTIMO_VBLANK: u16 = 0xcb25; // ultimo VBlank apresentado
pub const EM_NMI: u16 = 0xcb26; // dentro do manipulador de NMI
pub const ARMADILHA_ENDERECO: u16 = 0xcb27; // u16, destino nao descoberto
pub const ULTIMO_DESPACHO: u16 = 0xcb2f; // u16, ultimo destino do despachante
pub const ESTADO_PC: u16 = 0xcb40; // u16, PC do NES da instrucao atual (diagnostico)
/// Faixa comprimida sobreposta pela camada Window do GBC (mapa
/// $9C00), com 3 linhas de tiles (24 px): HUD nas linhas fonte 3-5
/// (texto denso em 3-4 e a linha 5 vazia como respiro abaixo da
/// segunda linha, que encostava no cenario e parecia cortada) ou
/// logo nas linhas fonte 9-11 (logo denso em 10-11 e a linha 9
/// vazia como respiro acima, sem o topo colado na borda da tela).
/// Ver decidir_hud no runtime. HUD_APRESENTADO guarda o estado ja transferido, para
/// a transicao ligar/desligar nao ficar presa no caminho rapido de
/// "so rolagem mudou".
pub const HUD_ATIVO: u16 = 0xcb29;
pub const HUD_APRESENTADO: u16 = 0xcb2a;
/// Buffers da faixa (3 linhas de 32 tiles, so 20 usados por linha):
/// tiles na WRAM fixa depois do buffer da janela ($CC00+608=$CE60,
/// 96 bytes ate $CEE0, antes do buffer de OAM em $CF00) e atributos
/// no banco 3 depois dos atributos da janela ($D000+608=$D260).
pub const HUD_BUFFER: u16 = 0xce80; // 96 bytes, fonte do GDMA do HUD
pub const HUD_ATRIBUTOS: u16 = 0xd280; // 96 bytes no banco 3 da WRAM
/// Sprite 0 virtual: leituras de $2002 desde o VBlank contam como
/// linhas virtuais, para a espera do split nao ficar amarrada ao LY
/// real do GBC (serializava a logica a ~10 quadros/s na partida).
pub const SPRITE0_LEITURAS: u16 = 0xff9c; // HRAM (laco de espera $2002)
pub const SPRITE0_LIMIAR: u16 = 0xff9d; // HRAM: limiar em linhas do GBC (cache)
pub const SPRITE0_Y_CACHE: u16 = 0xff9e; // HRAM: Y do sprite 0 do cache
/// VBlanks que chegaram dentro do manipulador: nao entram em
/// NMI_PENDENTE (senao a fronteira de cada opcode chamava
/// verificar_interrupcao so para retornar), o RTI transfere a fila.
pub const NMI_FILA: u16 = 0xcb2e;
/// Teto da fila de NMI (pendente + fila do manipulador). Era 8;
/// na etapa 5 subiu para 32 com medicao: menos quadros de logica
/// descartados nos picos de apresentacao (a entrega continua um
/// NMI por vez, na fronteira; o teto so limita o catch-up).
pub const TETO_FILA_NMI: u8 = 32;
/// Cache de 1 entrada do despachante (RTS volta sempre ao mesmo
/// chamador nos lacos quentes).
pub const DESP_CACHE_NES: u16 = 0xcb35; // u16
pub const DESP_CACHE_GBC: u16 = 0xcb37; // u16
pub const DESP_CACHE_BANCO: u16 = 0xcb39;
/// Apresentacao assincrona: bits do VIDEO_SUJO_ATUAL aguardando o
/// VBlank para GDMA/paletas/OAM, e a flag de que ha algo pendente.
/// Bit5 (0x20) nao vem do VIDEO_SUJO: e a faixa comprimida (tiles
/// renderizados em FAIXA_TILES) aguardando GDMA para $9000.
pub const APRESENTAR_BITS: u16 = 0xcb3a;
pub const APRESENTAR_PENDENTE: u16 = 0xcb3b;
/// Mascara PPU "de apresentacao": jogos com split desligam a
/// renderizacao no meio do quadro (mascara $06 no Antarctic) e a
/// apresentacao amostava essa fase, forcando a paleta de fundo ao
/// backdrop (letras de BG sumindo, quadros pretos). Guardamos a
/// ultima mascara com BG/sprites ligados e so apagamos a tela se
/// nenhum ligamento acontecer por varios VBlanks seguidos (tela de
/// carregamento de verdade).
pub const MASCARA_LIGADA: u16 = 0xff8c; // HRAM livre (DMA de OAM em $FF90)
pub const MASCARA_EFETIVA: u16 = 0xff8d; // calculada no aplicar_video
pub const RENDER_DESLIGADO_VBLANKS: u16 = 0xcb3c; // VBlanks sem ligar render
pub const MASCARA_LIGOU: u16 = 0xcb3d; // ligou render desde o ultimo VBlank
pub const TELA_APAGADA: u16 = 0xcb3e; // apresentacao forcou backdrop
/// Faixa comprimida na Window (HUD linhas 3-5 ou logo linhas 9-11):
/// a primeira linha fonte da nametable, a fisica e a pattern table
/// travadas na decisao (a amostragem no meio do split nao pode mudar
/// a faixa), e quantas decisoes seguidas falharam (histerese contra
/// amostragem).
pub const FAIXA_LINHA: u16 = 0xff8e; // 3 = HUD (3-5), 9 = logo (9-11)
pub const FAIXA_FALHAS: u16 = 0xcb3f;
pub const FAIXA_FISICA: u16 = 0xc840;
pub const FAIXA_PADRAO: u16 = 0xc841; // ctrl bit4 na decisao (0/0x10)
pub const FAIXA_X0: u16 = 0xc843; // origem da janela BG com faixa (rolagem zero)
pub const FAIXA_Y0: u16 = 0xc844;
pub const FAIXA_SUJO: u16 = 0xc845; // conteudo da faixa difere do cache
pub const FAIXA_CONTA_SUJA: u16 = 0xc846; // linhas candidatas mudaram: recontar
pub const FAIXA_LINHA_SUJA: u16 = 0xc847; // bits0-2: linha da faixa mudou no cache
pub const FAIXA_CONTEUDO_SUJO: u16 = 0xc848; // escrita nas linhas fonte da faixa
/// Rascunho da renderizacao da faixa (WRAM fixa livre entre a paleta
/// $C820+32 e a OAM $C900): 16 pedacos comprimidos de 5 bits e os 60
/// atributos de destino antes de irem para HUD_ATRIBUTOS.
pub const FAIXA_RASCUNHO: u16 = 0xc850; // 16 bytes (plano0 8 + plano1 8)
pub const FAIXA_ATRIBUTOS_RASCUNHO: u16 = 0xc860; // 60 bytes
/// Tiles comprimidos da faixa: 60 tiles de 16 bytes no banco 4 da
/// WRAM, fonte do GDMA para a area $9000-$93BF da VRAM banco 0 (area
/// que a conversao da CHR nao usa; acessivel com LCDC bit4=0, tiles
/// com sinal 0-59, so durante as 24 linhas da faixa). O cache guarda
/// os 96 tiles fonte + 24 bytes de atributo + assinatura, para so
/// re-renderizar quando o placar/logo realmente muda.
pub const BANCO_WRAM_FAIXA: u8 = 4;
pub const FAIXA_TILES: u16 = 0xd000; // 960 bytes no banco 4
pub const FAIXA_CACHE: u16 = 0xd3c0; // 96 tiles + 24 attrs + assinatura
/// Contador de sprites mantidos na conversao da OAM (selecao dos 40
/// visiveis no corte entre os 64 do NES).
pub const OAM_MANTIDOS: u16 = 0xc842;
/// Rascunhos dedicados (0.5.4): o despachante e a aplicacao de
/// paletas nao podem usar TEMP2/TEMP3, que o codigo traduzido mantem
/// vivos dentro de um opcode (ADC, shifts) e que a interrupcao de
/// VBlank sobrescreveria no meio da instrucao.
pub const DESP_TEMP_BANCO: u16 = 0xcb31;
pub const DESP_TEMP_LO: u16 = 0xcb32;
pub const PALETA_TEMP: u16 = 0xcb33;
/// Cache do despachante com 32 entradas de 5 bytes (tag NES u16,
/// destino GBC u16, banco), indexado por (L xor H) & 31:
/// endereco: RTS volta para muitos chamadores, nao um so.
pub const DESP_CACHE16: u16 = 0xcb50;
pub const DESP_TEMP_GBC_HI: u16 = 0xcb34;
/// $CB42, nao $CB3C do patch de desempenho: $CB3C e
/// RENDER_DESLIGADO_VBLANKS da rodada grafica (faixa/mascara).
pub const DESP_TEMP_INDICE: u16 = 0xcb42;

/// Pendencias da faixa para o GDMA do VBlank: bits0-2 = linhas de
/// tiles a transferir (so a linha que mudou, 320 bytes), bit3 =
/// mapa/atributos a transferir, bit4 = mapa ja escrito no buffer
/// (o mapa e constante: tiles 0-19/20-39/40-59; so escreve uma vez).
pub const FAIXA_PENDENTE: u16 = 0xc849;
/// Paleta de BG cuja cor 1 e a cor de fundo (backdrop), para a
/// linha de respiro da faixa ser opaca nessa cor: sem isso os
/// sprites atras do BG (montanhas distantes do Antarctic, NES
/// y=91) vazam pelo respiro transparente, onde no NES o ceu opaco
/// os escondia. $FF = nenhuma paleta serve, respiro transparente.
pub const FAIXA_RESPIRO_PALETA: u16 = 0xc84a;

/// Janela incremental: tiles da sombra que mudaram desde a ultima
/// copia da janela (vx, vy virtuais, 2 bytes por tile, ate 48).
/// Com a origem (X0/Y0/HUD) igual a da ultima copia, copiar_janela
/// so reaplica esses tiles no buffer -- identico a copia completa,
/// porque a sombra so muda por escrever_ppu_dados, que registra
/// cada byte alterado (estouro ou origem nova = copia completa).
pub const JANELA_SUJOS: u16 = 0xcb43; // quantidade na lista
pub const JANELA_SUJOS_ESTOURO: u16 = 0xcb44;
pub const JANELA_X0_ANTERIOR: u16 = 0xcb45;
pub const JANELA_Y0_ANTERIOR: u16 = 0xcb46;
pub const JANELA_HUD_ANTERIOR: u16 = 0xcb47;
pub const JANELA_SUJO_PTR: u16 = 0xcb48; // u16, cursor da lista
pub const JANELA_LISTA_SUJOS: u16 = 0xcfa0; // 48 * 2 bytes, apos OAM_BUFFER_GBC

/// Conversao de OAM: banco VRAM dos sprites e modo 8x16, decididos
/// uma vez por aplicar_oam (antes eram relidos do PPU_CTRL a cada
/// sprite).
pub const OAM_BANCO: u16 = 0xcb4b;
pub const OAM_8X16: u16 = 0xcb4c;

/// Tick de audio desacoplado (etapa 5): o VBlank do GBC enfileira
/// ticks na taxa fixa da tela e a fronteira de cabeca de laco os
/// entrega ao driver do jogo fora do fluxo da logica (ver
/// detectar_audio_desacoplado no rebaixador). LATCH_TRIANGULO trava "o contador do triangulo chegou a 1" para
/// o unico leitor externo nao perder o valor entre amostragens da
/// logica; TICK_RETORNO guarda o endereco NES da fronteira que
/// entregou o tick. WRAM limpa no boot: comecam em zero.
/// Ticks de audio aguardando entrega na fronteira (teto 3); o bit
/// "devido" que a fronteira le mora em NMI_PENDENTE bit7.
pub const TICKS_AUDIO_PENDENTES: u16 = 0xcb4d;
pub const LATCH_TRIANGULO: u16 = 0xcb4f;
pub const TICK_RETORNO: u16 = 0xc84b; // u16

/// Etapa 5 (graficos): estado da apresentacao corrigida. Regiao
/// $C8A0-$C8BF estava livre (entre FAIXA_ATRIBUTOS_RASCUNHO, que
/// termina em $C89B, e OAM_NES em $C900).
/// FAIXA_TRANSFERIDA: a faixa ja esta na VRAM (tiles+mapa+atributos
/// transferidos num VBlank); a Window so liga com ela (ou com a
/// transferencia garantida neste VBlank), nunca sobre faixa preta/
/// lixo de uma cena anterior. Limpa na desativacao/retrava.
pub const FAIXA_TRANSFERIDA: u16 = 0xc8a0;
/// Handshake do buffer unico da faixa: 1 enquanto copiar_hud
/// prepara; a ISR nao consome FAIXA_PENDENTE nesse intervalo (o
/// bit5 setado no meio da copia era consumido e perdido).
pub const FAIXA_PREPARANDO: u16 = 0xc8a1;
/// Histerese da faixa em VBlanks (nao em decisoes): desde quando a
/// decisao vem falhando; a ISR desativa apos 3 VBlanks mesmo sem
/// escrita estrutural nova (faixa travada atravessando troca de
/// cena era a barra preta do mapa ANTARCTICA).
pub const FAIXA_FALHANDO: u16 = 0xc8a2;
pub const FAIXA_FALHA_DESDE: u16 = 0xc8a3;
/// Buffer da janela difere do mapa $9800 da VRAM: so entao o GDMA
/// de 608 bytes roda no VBlank (antes rodava sempre e estourava o
/// prazo de 4560 dots junto do resto da apresentacao).
pub const JANELA_BUFFER_SUJO: u16 = 0xc8a4;
/// Mascara de slots de paleta sujos (32 slots BG+OBJ, 4 bytes):
/// a ISR so escreve as cores que mudaram (antes o laco de CPU das
/// 64 cores custava ~11,5 mil T e cruzava o modo 3, onde a escrita
/// de paleta e ignorada sem retry).
pub const PALETA_SUJA_MASK: u16 = 0xc8a5; // 4 bytes
pub const PALETA_MODO_BACKDROP: u16 = 0xc8a9; // backdrop forcado ja aplicado
pub const PALETA_SLOT: u16 = 0xc8aa; // rascunho da ISR de paletas
/// Split de rolagem agendado: SCX/SCY desejados abaixo da faixa,
/// aplicados pela rotina STAT em LY=24 (a aplicacao em tempo de
/// logica, fora de fase com o LY, gerava o jitter SCX 0/7).
pub const SPLIT_SCX: u16 = 0xc8ab;
pub const SPLIT_SCY: u16 = 0xc8ac;
pub const SPLIT_VALIDO: u16 = 0xc8ad;
/// Layout da faixa 28->20 (etapa 5): descartar ate 4 colunas de
/// tile vazias nas 3 linhas e comprimir 224->160 em vez de
/// 256->160 (a maioria de area por pixel e identica a amostragem
/// pontual atual; o ganho vem de nao gastar pixels com vao).
/// Sem 4 colunas vazias, volta a compressao 32->20 anterior.
pub const FAIXA_LAYOUT_VALIDO: u16 = 0xc8ae;
pub const FAIXA_MODO28: u16 = 0xc8af;
pub const FAIXA_DESCARTADAS: u16 = 0xc8b0; // bitmap 4 bytes das colunas fora
pub const FAIXA_LAYOUT_TEMP: u16 = 0xc8b4; // rascunho do layout (4 bytes)
/// Colunas mantidas (28 bytes) e coluna fonte do atributo de cada
/// tile de destino (20 bytes), no banco 4 depois do cache da faixa.
pub const FAIXA_COLUNAS: u16 = 0xd440;
pub const FAIXA_ATRIBUTO_COLUNA: u16 = 0xd460;
/// Rascunho do orcamento da ISR de apresentacao (adiamentos).
pub const APRESENTAR_ORCAMENTO: u16 = 0xc8b8;
pub const PALETA_BYTE: u16 = 0xc8b9; // rascunho da ISR de paletas
pub const PALETA_BIT: u16 = 0xc8ba;
/// Sombra RGB555 das paletas (64 bytes, 2 por slot), pre-computada
/// na escrita de $3Fxx: a ISR so copia bytes, sem buscar na tabela
/// (o laco por slot empurrava o GDMA seguinte para o modo 3).
pub const PALETA_RGB_SOMBRA: u16 = 0xc8c0;
pub const PALETA_SLOT_ORIGINAL: u16 = 0xc8bb;
