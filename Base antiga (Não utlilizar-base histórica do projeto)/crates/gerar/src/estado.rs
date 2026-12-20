//! Mapa de memoria do runtime no GBC.
//!
//! A RAM do NES (2 KiB) fica em $C000-$C7FF: o endereco so muda no byte
//! alto, como previa a arquitetura. O estado da CPU 6502 e os sombreados
//! (shadows) da PPU ficam logo acima, fora do alcance do jogo.

pub const RAM_NES: u16 = 0xc000; // $0000-$07FF do NES
pub const ESTADO_A: u16 = 0xc800;
pub const ESTADO_X: u16 = 0xc801;
pub const ESTADO_Y: u16 = 0xc802;
pub const ESTADO_S: u16 = 0xc803;
pub const ESTADO_P: u16 = 0xc804;
pub const TEMP0: u16 = 0xc805;
pub const TEMP1: u16 = 0xc806;
pub const TEMP2: u16 = 0xc807;
pub const TEMP3: u16 = 0xc808;
pub const BANCO_CODIGO: u16 = 0xc809; // banco MBC5 do codigo traduzido (1)
pub const NMI_PENDENTE: u16 = 0xc80a;
pub const PPU_CTRL: u16 = 0xc80b;
pub const PPU_MASCARA: u16 = 0xc80c;
pub const PPU_ESTADO: u16 = 0xc80d; // bit7 vblank travado ate ler $2002
pub const PPU_ALTERNANCIA: u16 = 0xc80e; // w toggle de $2005/$2006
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
pub const OAM_BUFFER_GBC: u16 = 0xcd00; // 160 bytes, fonte do DMA FF46
pub const JANELA_BUFFER: u16 = 0xcc00; // 1 KiB, fonte do GDMA da janela
pub const VBLANK_TOTAL: u16 = 0xcb21;
pub const PPU_T: u16 = 0xcb22; // registrador t do loopy (u16)
pub const PPU_X_FINO: u16 = 0xcb24; // x fino do loopy (3 bits)
