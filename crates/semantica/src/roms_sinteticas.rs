// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! ROMs sintéticas próprias da etapa 8 para validar os mappers sem
//! nenhum ROM comercial: UxROM (2), CNROM (3) e MMC1 (1).
//!
//! Cada uma desenha uma cena simples (faixa de tiles) e, no NMI a
//! cada 32 quadros, troca de banco de verdade em execução:
//!
//! - **UxROM**: 4 bancos PRG de 16 KiB, CHR RAM com tiles enviados
//!   pela CPU. O banco fixo chama `JSR $8000`; cada banco comutável
//!   tem rotina própria no mesmo endereço (tiles e cor diferentes,
//!   dado lido da tabela do banco, contador em RAM por banco). A
//!   escrita de troca vai para `$BFFF`, onde todos os bancos têm
//!   `$FF` — o conflito de barramento (`valor & byte`) não morde,
//!   como um jogo correto faria com tabela de bancos.
//! - **CNROM**: PRG de 32 KiB, CHR ROM de 32 KiB (4 bancos de
//!   8 KiB). O tile da cena tem padrão diferente em cada banco CHR;
//!   a troca no NMI muda a cena sem tocar na nametable.
//! - **MMC1**: 4 bancos PRG, CHR ROM de 16 KiB (4 bancos de
//!   4 KiB). Registrador serial de verdade: controle (espelhamento
//!   vertical/tela única, PRG fixo-alto, CHR 4+4), CHR0 e PRG a
//!   cada cena, mais `JSR $8000` no banco comutável.

use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Mini-montador 6502 (só o que as sintéticas usam, com rótulos)
// ---------------------------------------------------------------------------

struct Montador {
    base: u16,
    bytes: Vec<u8>,
    rotulos: BTreeMap<String, u16>,
    pendentes: Vec<(usize, String, bool)>, // (posição, rótulo, relativo?)
}

impl Montador {
    fn novo(base: u16) -> Montador {
        Montador {
            base,
            bytes: Vec::new(),
            rotulos: BTreeMap::new(),
            pendentes: Vec::new(),
        }
    }
    fn aqui(&self) -> u16 {
        self.base + self.bytes.len() as u16
    }
    fn rotulo(&mut self, nome: &str) {
        self.rotulos.insert(nome.to_string(), self.aqui());
    }
    fn emitir(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
    fn imediato(&mut self, opcode: u8, valor: u8) {
        self.emitir(&[opcode, valor]);
    }
    fn pagina_zero(&mut self, opcode: u8, endereco: u8) {
        self.emitir(&[opcode, endereco]);
    }
    fn absoluto(&mut self, opcode: u8, endereco: u16) {
        self.emitir(&[opcode, endereco as u8, (endereco >> 8) as u8]);
    }
    fn absoluto_rotulo(&mut self, opcode: u8, nome: &str) {
        self.bytes.push(opcode);
        self.pendentes
            .push((self.bytes.len(), nome.to_string(), false));
        self.emitir(&[0, 0]);
    }
    fn desvio(&mut self, opcode: u8, nome: &str) {
        self.bytes.push(opcode);
        self.pendentes
            .push((self.bytes.len(), nome.to_string(), true));
        self.bytes.push(0);
    }
    fn endereco(&self, nome: &str) -> u16 {
        *self.rotulos.get(nome).unwrap_or_else(|| panic!("rotulo sintetico ausente: {nome}"))
    }
    fn finalizar(mut self) -> Vec<u8> {
        for (posicao, nome, relativo) in &self.pendentes {
            let alvo = *self
                .rotulos
                .get(nome)
                .unwrap_or_else(|| panic!("rotulo sintetico ausente: {nome}"));
            if *relativo {
                let seguinte = self.base + *posicao as u16 + 1;
                let desloc = alvo as i32 - seguinte as i32;
                assert!(
                    (-128..=127).contains(&desloc),
                    "desvio sintetico fora de alcance: {nome} {desloc}"
                );
                self.bytes[*posicao] = desloc as i8 as u8;
            } else {
                self.bytes[*posicao] = alvo as u8;
                self.bytes[*posicao + 1] = (alvo >> 8) as u8;
            }
        }
        self.bytes
    }
}

// Atalhos de instrução.
impl Montador {
    fn sei(&mut self) { self.bytes.push(0x78); }
    fn cld(&mut self) { self.bytes.push(0xd8); }
    fn rts(&mut self) { self.bytes.push(0x60); }
    fn rti(&mut self) { self.bytes.push(0x40); }
    fn pha(&mut self) { self.bytes.push(0x48); }
    fn pla(&mut self) { self.bytes.push(0x68); }
    fn txa(&mut self) { self.bytes.push(0x8a); }
    fn tax(&mut self) { self.bytes.push(0xaa); }
    fn tya(&mut self) { self.bytes.push(0x98); }
    fn tay(&mut self) { self.bytes.push(0xa8); }
    fn txs(&mut self) { self.bytes.push(0x9a); }
    fn inx(&mut self) { self.bytes.push(0xe8); }
    fn dex(&mut self) { self.bytes.push(0xca); }
    fn dey(&mut self) { self.bytes.push(0x88); }
    fn lsr_a(&mut self) { self.bytes.push(0x4a); }
    fn lda_imm(&mut self, v: u8) { self.imediato(0xa9, v); }
    fn ldx_imm(&mut self, v: u8) { self.imediato(0xa2, v); }
    fn ldy_imm(&mut self, v: u8) { self.imediato(0xa0, v); }
    fn cmp_imm(&mut self, v: u8) { self.imediato(0xc9, v); }
    fn cpx_imm(&mut self, v: u8) { self.imediato(0xe0, v); }
    fn and_imm(&mut self, v: u8) { self.imediato(0x29, v); }
    fn lda_zp(&mut self, e: u8) { self.pagina_zero(0xa5, e); }
    fn sta_zp(&mut self, e: u8) { self.pagina_zero(0x85, e); }
    fn inc_zp(&mut self, e: u8) { self.pagina_zero(0xe6, e); }
    fn lda_abs(&mut self, e: u16) { self.absoluto(0xad, e); }
    fn sta_abs(&mut self, e: u16) { self.absoluto(0x8d, e); }
    fn inc_abs(&mut self, e: u16) { self.absoluto(0xee, e); }
    fn inc_abs_x(&mut self, e: u16) { self.absoluto(0xfe, e); }
    fn bit_abs(&mut self, e: u16) { self.absoluto(0x2c, e); }
    fn lda_abs_x(&mut self, e: u16) { self.absoluto(0xbd, e); }
    fn jmp_rotulo(&mut self, nome: &str) { self.absoluto_rotulo(0x4c, nome); }
    fn jsr_rotulo(&mut self, nome: &str) { self.absoluto_rotulo(0x20, nome); }
    fn jsr_abs(&mut self, e: u16) { self.absoluto(0x20, e); }
    fn bpl(&mut self, nome: &str) { self.desvio(0x10, nome); }
    fn bne(&mut self, nome: &str) { self.desvio(0xd0, nome); }
    fn beq(&mut self, nome: &str) { self.desvio(0xf0, nome); }
}

/// Tiles de 16 bytes (plano 0 + plano 1 iguais = cor 3 onde há pixel).
fn tile(padrao: [u8; 8]) -> [u8; 16] {
    let mut tile = [0u8; 16];
    tile[..8].copy_from_slice(&padrao);
    tile[8..].copy_from_slice(&padrao);
    tile
}

fn tiles_cena() -> Vec<[u8; 16]> {
    vec![
        tile([0x00; 8]),                                     // 0 vazio
        tile([0xff; 8]),                                     // 1 sólido
        tile([0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55]), // 2 xadrez
        tile([0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00]), // 3 listras H
        tile([0x88; 8]),                                     // 4 listras V
    ]
}

const PALETA: [u8; 16] = [
    0x0f, 0x16, 0x2a, 0x30, //
    0x0f, 0x11, 0x21, 0x31, //
    0x0f, 0x15, 0x25, 0x35, //
    0x0f, 0x19, 0x29, 0x39,
];

/// Sub-rotinas comuns do banco fixo: espera de vblank, paleta,
/// limpeza da nametable e desenho da faixa da cena.
fn subrotinas_comuns(m: &mut Montador, com_tiles_chr_ram: bool) {
    m.rotulo("espera_vblank");
    m.bit_abs(0x2002);
    m.bpl("espera_vblank");
    m.rts();

    if com_tiles_chr_ram {
        // Envia os 5 tiles de "tiles_dados" para a CHR RAM em $0000.
        m.rotulo("enviar_tiles");
        m.lda_imm(0x00);
        m.sta_abs(0x2006);
        m.sta_abs(0x2006);
        m.ldx_imm(0);
        m.rotulo("enviar_tiles_laco");
        m.lda_abs_x(0xc400);
        m.sta_abs(0x2007);
        m.inx();
        m.cpx_imm(80);
        m.bne("enviar_tiles_laco");
        m.rts();
    }

    m.rotulo("enviar_paleta");
    m.lda_imm(0x3f);
    m.sta_abs(0x2006);
    m.lda_imm(0x00);
    m.sta_abs(0x2006);
    m.ldx_imm(0);
    m.rotulo("enviar_paleta_laco");
    m.lda_abs_x(0xc500);
    m.sta_abs(0x2007);
    m.inx();
    m.cpx_imm(16);
    m.bne("enviar_paleta_laco");
    m.rts();

    m.rotulo("limpar_nametable");
    m.lda_imm(0x20);
    m.sta_abs(0x2006);
    m.lda_imm(0x00);
    m.sta_abs(0x2006);
    m.ldy_imm(4);
    m.rotulo("limpar_pagina");
    m.ldx_imm(0);
    m.rotulo("limpar_laco");
    m.lda_imm(0);
    m.sta_abs(0x2007);
    m.inx();
    m.bne("limpar_laco");
    m.dey();
    m.bne("limpar_pagina");
    m.rts();

    // Faixa da cena: linha 9 com tile 2, linhas 10-15 com tile 1.
    m.rotulo("desenhar_cena");
    m.lda_imm(0x21);
    m.sta_abs(0x2006);
    m.lda_imm(0x20);
    m.sta_abs(0x2006);
    m.ldx_imm(32);
    m.rotulo("cena_linha_topo");
    m.lda_imm(2);
    m.sta_abs(0x2007);
    m.dex();
    m.bne("cena_linha_topo");
    m.ldx_imm(192);
    m.rotulo("cena_faixa");
    m.lda_imm(1);
    m.sta_abs(0x2007);
    m.dex();
    m.bne("cena_faixa");
    m.rts();
}

/// Prólogo de reset comum: pilha, dois vblanks, render desligado.
fn prologo_reset(m: &mut Montador) {
    m.sei();
    m.cld();
    m.ldx_imm(0xff);
    m.txs();
    m.jsr_rotulo("espera_vblank");
    m.jsr_rotulo("espera_vblank");
    m.lda_imm(0);
    m.sta_abs(0x2000);
    m.sta_abs(0x2001);
}

/// Liga NMI + BG e espera no laço principal; todo o trabalho da cena
/// acontece no NMI (contador de quadros em $10).
fn ligar_e_laco(m: &mut Montador) {
    m.lda_imm(0x80);
    m.sta_abs(0x2000);
    m.lda_imm(0x1e);
    m.sta_abs(0x2001);
    // Rolagem zero: sem isto o registrador t do loopy, deixado pelas
    // escritas $2006 da cena, desloca a tela (comportamento real).
    m.lda_imm(0);
    m.sta_abs(0x2005);
    m.sta_abs(0x2005);
    m.rotulo("laco_principal");
    m.jmp_rotulo("laco_principal");
}

/// Salva/restaura A/X/Y em volta do corpo do NMI (rótulos nmi/nmi_fim).
fn nmi_abre(m: &mut Montador) {
    m.rotulo("nmi");
    m.pha();
    m.txa();
    m.pha();
    m.tya();
    m.pha();
    m.inc_zp(0x10);
    m.lda_zp(0x10);
    m.and_imm(0x1f);
    m.beq("nmi_corpo");
    m.jmp_rotulo("nmi_fim");
    m.rotulo("nmi_corpo");
}
fn nmi_fecha(m: &mut Montador) {
    m.rotulo("nmi_fim");
    // Restaura controle e rolagem zero: o corpo do NMI escreveu em
    // $2006/$2007 e deixou o loopy apontando para a VRAM.
    m.lda_imm(0x80);
    m.sta_abs(0x2000);
    m.lda_imm(0);
    m.sta_abs(0x2005);
    m.sta_abs(0x2005);
    m.pla();
    m.tay();
    m.pla();
    m.tax();
    m.pla();
    m.rti();
}

fn cabecalho(mapper: u16, bancos_prg: u8, bancos_chr: u8) -> Vec<u8> {
    let mut bytes = vec![0u8; 16];
    bytes[0..4].copy_from_slice(b"NES\x1a");
    bytes[4] = bancos_prg;
    bytes[5] = bancos_chr;
    bytes[6] = (((mapper & 0x0f) as u8) << 4) | 0x01; // espelhamento vertical
    bytes[7] = (mapper & 0xf0) as u8;
    bytes
}

fn por(prg: &mut [u8], banco: usize, endereco: u16, dados: &[u8]) {
    let inicio = banco * 16 * 1024 + (endereco as usize & 0x3fff);
    prg[inicio..inicio + dados.len()].copy_from_slice(dados);
}

fn vetores(prg: &mut [u8], nmi: u16, reset: u16) {
    let base = prg.len() - 6;
    prg[base..base + 2].copy_from_slice(&nmi.to_le_bytes());
    prg[base + 2..base + 4].copy_from_slice(&reset.to_le_bytes());
    prg[base + 4..base + 6].copy_from_slice(&nmi.to_le_bytes());
}

/// Rotina do banco comutável (UxROM/MMC1) em $8000: reescreve as
/// linhas 10-11 da cena com o tile do banco, troca a cor 1 da
/// paleta pelo dado da tabela do banco ($8100), conta a visita em
/// $30+banco e guarda o marcador $8101 em $40+banco.
fn rotina_banco_comutavel(banco: u8) -> Vec<u8> {
    let mut m = Montador::novo(0x8000);
    m.lda_imm(0x21);
    m.sta_abs(0x2006);
    m.lda_imm(0x40);
    m.sta_abs(0x2006);
    m.ldx_imm(64);
    m.rotulo("rotina_faixa");
    m.lda_imm(banco + 1);
    m.sta_abs(0x2007);
    m.dex();
    m.bne("rotina_faixa");
    m.lda_imm(0x3f);
    m.sta_abs(0x2006);
    m.lda_imm(0x01);
    m.sta_abs(0x2006);
    m.lda_abs(0x8100);
    m.sta_abs(0x2007);
    m.inc_abs(0x0030 + banco as u16);
    m.lda_abs(0x8101);
    m.sta_zp(0x40 + banco);
    m.rts();
    m.finalizar()
}

/// ROM sintética UxROM: 64 KiB PRG (4 bancos), CHR RAM.
pub fn rom_uxrom() -> Vec<u8> {
    let mut prg = vec![0u8; 64 * 1024];
    let cores = [0x16u8, 0x1a, 0x12];
    for banco in 0..3u8 {
        por(&mut prg, banco as usize, 0x8000, &rotina_banco_comutavel(banco));
        por(&mut prg, banco as usize, 0x8100, &[cores[banco as usize], 0xb0 + banco]);
        por(&mut prg, banco as usize, 0xbfff, &[0xff]);
    }
    // Banco fixo (3) em $C000.
    let mut m = Montador::novo(0xc000);
    m.rotulo("reset");
    prologo_reset(&mut m);
    m.jsr_rotulo("enviar_tiles");
    m.jsr_rotulo("enviar_paleta");
    m.jsr_rotulo("limpar_nametable");
    m.jsr_rotulo("desenhar_cena");
    m.lda_imm(0);
    m.sta_abs(0xbfff); // banco 0 (conflito: $FF & 0 = 0)
    m.jsr_abs(0x8000);
    ligar_e_laco(&mut m);
    nmi_abre(&mut m);
    m.inc_zp(0x12);
    m.lda_zp(0x12);
    m.cmp_imm(3);
    m.bne("nmi_banco_ok");
    m.lda_imm(0);
    m.sta_zp(0x12);
    m.rotulo("nmi_banco_ok");
    m.sta_abs(0xbfff); // troca o banco comutável
    m.jsr_abs(0x8000); // rotina do banco novo, mesmo endereço
    nmi_fecha(&mut m);
    subrotinas_comuns(&mut m, true);
    let nmi = m.endereco("nmi");
    let codigo = m.finalizar();
    assert!(codigo.len() < 0x400, "codigo fixo UxROM estourou: {}", codigo.len());
    por(&mut prg, 3, 0xc000, &codigo);
    let tiles: Vec<u8> = tiles_cena().into_iter().flatten().collect();
    por(&mut prg, 3, 0xc400, &tiles);
    por(&mut prg, 3, 0xc500, &PALETA);
    vetores(&mut prg, nmi, 0xc000);
    let mut bytes = cabecalho(2, 4, 0);
    bytes.extend_from_slice(&prg);
    bytes
}

/// ROM sintética CNROM: 32 KiB PRG, 32 KiB CHR (4 bancos de 8 KiB).
pub fn rom_cnrom() -> Vec<u8> {
    let mut prg = vec![0u8; 32 * 1024];
    por(&mut prg, 0, 0xbfff, &[0xff]);
    let mut m = Montador::novo(0xc000);
    m.rotulo("reset");
    prologo_reset(&mut m);
    m.jsr_rotulo("enviar_paleta");
    m.jsr_rotulo("limpar_nametable");
    m.jsr_rotulo("desenhar_cena");
    ligar_e_laco(&mut m);
    nmi_abre(&mut m);
    m.inc_zp(0x12);
    m.lda_zp(0x12);
    m.and_imm(0x03);
    m.sta_zp(0x12);
    m.tax();
    m.inc_abs_x(0x0030);
    m.sta_abs(0xbfff); // troca o banco CHR (conflito: $FF & banco)
    nmi_fecha(&mut m);
    subrotinas_comuns(&mut m, false);
    let nmi = m.endereco("nmi");
    let codigo = m.finalizar();
    assert!(codigo.len() < 0x400, "codigo CNROM estourou: {}", codigo.len());
    por(&mut prg, 1, 0xc000, &codigo);
    por(&mut prg, 1, 0xc500, &PALETA);
    vetores(&mut prg, nmi, 0xc000);
    // CHR: tile 1 com padrao por banco, tile 2 xadrez em todos.
    let padroes = [
        [0xff; 8],
        [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55],
        [0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00],
        [0x88; 8],
    ];
    let mut chr = vec![0u8; 32 * 1024];
    for (banco, padrao) in padroes.iter().enumerate() {
        let base = banco * 8 * 1024;
        chr[base + 16..base + 32].copy_from_slice(&tile(*padrao));
        chr[base + 32..base + 48]
            .copy_from_slice(&tile([0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55]));
        // Metade alta ($1000) igual, para pattern table $1000 tambem.
        chr[base + 0x1000 + 16..base + 0x1000 + 32].copy_from_slice(&tile(*padrao));
        chr[base + 0x1000 + 32..base + 0x1000 + 48]
            .copy_from_slice(&tile([0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55]));
    }
    let mut bytes = cabecalho(3, 2, 4);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&chr);
    bytes
}

/// Escrita serial do MMC1 com valor constante: reset do deslocador
/// (bit7) e 5 bits, LSB primeiro, no registrador do endereço.
fn escrever_mmc1(m: &mut Montador, endereco: u16, valor: u8) {
    m.lda_imm(0x80);
    m.sta_abs(0x8000);
    m.lda_imm(valor);
    for i in 0..5 {
        m.sta_abs(endereco);
        if i < 4 {
            m.lsr_a();
        }
    }
}

/// ROM sintética MMC1: 64 KiB PRG (4 bancos), 16 KiB CHR (4x4 KiB).
pub fn rom_mmc1() -> Vec<u8> {
    let mut prg = vec![0u8; 64 * 1024];
    let cores = [0x16u8, 0x1a, 0x12];
    for banco in 0..3u8 {
        por(&mut prg, banco as usize, 0x8000, &rotina_banco_comutavel(banco));
        por(&mut prg, banco as usize, 0x8100, &[cores[banco as usize], 0xb0 + banco]);
    }
    let mut m = Montador::novo(0xc000);
    m.rotulo("reset");
    m.sei();
    m.cld();
    m.ldx_imm(0xff);
    m.txs();
    // Controle: vertical (2) + PRG fixo-alto ($0C) + CHR 4+4 ($10).
    escrever_mmc1(&mut m, 0x8000, 0x1e);
    escrever_mmc1(&mut m, 0xa000, 0); // CHR0 = banco 4K 0
    escrever_mmc1(&mut m, 0xc000, 1); // CHR1 = banco 4K 1
    escrever_mmc1(&mut m, 0xe000, 0); // PRG comutável = banco 0
    m.jsr_rotulo("espera_vblank");
    m.jsr_rotulo("espera_vblank");
    m.lda_imm(0);
    m.sta_abs(0x2000);
    m.sta_abs(0x2001);
    m.jsr_rotulo("enviar_paleta");
    m.jsr_rotulo("limpar_nametable");
    m.jsr_rotulo("desenhar_cena");
    m.jsr_abs(0x8000);
    ligar_e_laco(&mut m);
    nmi_abre(&mut m);
    m.inc_zp(0x12);
    m.lda_zp(0x12);
    m.and_imm(0x03);
    m.sta_zp(0x12);
    // Cena 0..3: CHR0 = cena, PRG = cena % 3, espelhamento alterna
    // vertical (cena par) / tela única baixa (cena ímpar).
    for cena in 0..4u8 {
        m.lda_zp(0x12);
        m.cmp_imm(cena);
        m.bne(&format!("mmc1_cena_{}_nao", cena));
        escrever_mmc1(&mut m, 0x8000, if cena % 2 == 0 { 0x1e } else { 0x1c });
        escrever_mmc1(&mut m, 0xa000, cena);
        escrever_mmc1(&mut m, 0xe000, cena % 3);
        m.jmp_rotulo("mmc1_cena_pronta");
        m.rotulo(&format!("mmc1_cena_{}_nao", cena));
    }
    m.rotulo("mmc1_cena_pronta");
    m.jsr_abs(0x8000);
    nmi_fecha(&mut m);
    subrotinas_comuns(&mut m, false);
    let nmi = m.endereco("nmi");
    let codigo = m.finalizar();
    assert!(codigo.len() < 0x400, "codigo MMC1 estourou: {}", codigo.len());
    por(&mut prg, 3, 0xc000, &codigo);
    por(&mut prg, 3, 0xc500, &PALETA);
    vetores(&mut prg, nmi, 0xc000);
    // CHR 4K: tile 1 com padrão por banco, tile 2 xadrez.
    let padroes = [
        [0xff; 8],
        [0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55],
        [0xff, 0x00, 0xff, 0x00, 0xff, 0x00, 0xff, 0x00],
        [0x88; 8],
    ];
    let mut chr = vec![0u8; 16 * 1024];
    for (banco, padrao) in padroes.iter().enumerate() {
        let base = banco * 4096;
        chr[base + 16..base + 32].copy_from_slice(&tile(*padrao));
        chr[base + 32..base + 48]
            .copy_from_slice(&tile([0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55]));
    }
    let mut bytes = cabecalho(1, 4, 2);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&chr);
    bytes
}

// ---------------------------------------------------------------------------
// Etapa 12: sintéticas com HUD/contador para provar genericidade do
// redimensionamento automático (detecção + refluxo) fora do Antarctic.
// ---------------------------------------------------------------------------

/// Glifo de fonte sintética: caixa 6x7 contida (forma de glifo
/// provada), variante por banco CHR muda a espessura sem mudar índice.
fn glifo_fonte(variante: u8) -> [u8; 16] {
    let topo = if variante % 2 == 0 { 0x3c } else { 0x7e };
    tile([topo, 0x42, 0x42, 0x42, 0x42, 0x42, topo, 0x00])
}

/// Tiles 0x00..=0x60: vazio, cena, barra e fonte ASCII (dígitos,
/// letras maiúsculas e '-'), como um jogo com fonte em ASCII faria.
fn tiles_fonte(variante: u8) -> Vec<u8> {
    let mut tiles = vec![0u8; 0x61 * 16];
    tiles[16..32].copy_from_slice(&tile([0xff; 8])); // 1 sólido cena
    tiles[32..48].copy_from_slice(&tile([0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55, 0xaa, 0x55])); // 2
    tiles[0x12 * 16..0x12 * 16 + 16].copy_from_slice(&tile([0x66; 8])); // barra
    for codigo in 0x30u8..=0x5a {
        let base = codigo as usize * 16;
        tiles[base..base + 16].copy_from_slice(&glifo_fonte(variante));
    }
    tiles[0x40 * 16..0x40 * 16 + 16].copy_from_slice(&tile([0, 0, 0, 0x3c, 0, 0, 0, 0]));
    tiles
}

fn escrever_texto(m: &mut Montador, endereco: u16, texto: &[u8]) {
    m.lda_imm((endereco >> 8) as u8);
    m.sta_abs(0x2006);
    m.lda_imm(endereco as u8);
    m.sta_abs(0x2006);
    for &tile in texto {
        m.lda_imm(tile);
        m.sta_abs(0x2007);
    }
}

/// HUD linhas 3-4 + cena rolando linhas 9-15, contador com carry,
/// tempo decrementando e barra enchendo/esvaziando no NMI.
fn programa_hud(m: &mut Montador, com_tiles_chr_ram: bool, troca_banco: fn(&mut Montador)) {
    m.rotulo("reset");
    prologo_reset(m);
    if com_tiles_chr_ram {
        // Fonte em $C600..$C600+0x610 para CHR RAM $0000.
        m.lda_imm(0);
        m.sta_abs(0x2006);
        m.sta_abs(0x2006);
        m.ldx_imm(0);
        for pagina in 0..7u16 {
            m.rotulo(&format!("fonte_pagina_{pagina}"));
            m.lda_abs_x(0xc600 + pagina * 256);
            m.sta_abs(0x2007);
            m.inx();
            m.bne(&format!("fonte_pagina_{pagina}"));
        }
    }
    m.jsr_rotulo("enviar_paleta");
    m.jsr_rotulo("limpar_nametable");
    escrever_texto(m, 0x2062, b"SC-000000");
    escrever_texto(m, 0x206c, b"HI-000000");
    escrever_texto(m, 0x2076, b"STAGE-01");
    escrever_texto(m, 0x2082, b"TIME-0060");
    escrever_texto(m, 0x208c, b"REST090");
    escrever_texto(m, 0x2096, b"SPEED");
    m.jsr_rotulo("desenhar_cena");
    // Dígitos BCD em RAM: placar $20..$22, tempo $23..$24.
    m.lda_imm(0x30);
    for endereco in [0x20u8, 0x21, 0x22, 0x23] {
        m.sta_zp(endereco);
    }
    m.lda_imm(0x36);
    m.sta_zp(0x24);
    ligar_e_laco(m);
    // NMI todo quadro: placar sobe com carry, cena rola, barra
    // cicla, tempo desce a cada 60, banco troca a cada 32.
    m.rotulo("nmi");
    m.pha();
    m.txa();
    m.pha();
    m.tya();
    m.pha();
    m.inc_zp(0x10);
    m.inc_zp(0x22);
    m.lda_zp(0x22);
    m.cmp_imm(0x3a);
    m.bne("placar_pronto");
    m.lda_imm(0x30);
    m.sta_zp(0x22);
    m.inc_zp(0x21);
    m.lda_zp(0x21);
    m.cmp_imm(0x3a);
    m.bne("placar_pronto");
    m.lda_imm(0x30);
    m.sta_zp(0x21);
    m.inc_zp(0x20);
    m.rotulo("placar_pronto");
    escrever_texto_ram(m, 0x2068, &[0x20, 0x21, 0x22]);
    // Barra: largura 0..4 pelo contador >> 3 & 3, mais 1.
    m.lda_imm(0x20);
    m.sta_abs(0x2006);
    m.lda_imm(0x9b);
    m.sta_abs(0x2006);
    m.lda_zp(0x10);
    m.lsr_a();
    m.lsr_a();
    m.lsr_a();
    m.and_imm(0x03);
    m.tax();
    m.inx();
    m.rotulo("barra_cheia");
    m.lda_imm(0x12);
    m.sta_abs(0x2007);
    m.dex();
    m.bne("barra_cheia");
    m.ldx_imm(4);
    m.rotulo("barra_vazia");
    m.lda_imm(0);
    m.sta_abs(0x2007);
    m.dex();
    m.bne("barra_vazia");
    // Tempo a cada 60 quadros.
    m.lda_zp(0x10);
    m.cmp_imm(60);
    m.bne("tempo_pronto");
    m.lda_imm(0);
    m.sta_zp(0x10);
    m.lda_zp(0x24);
    m.cmp_imm(0x30);
    m.beq("tempo_dezena");
    // decrementa unidade: A = A - 1 via ADC #$FF com carry limpo
    m.emitir(&[0x18, 0x69, 0xff]); // CLC; ADC #$FF
    m.sta_zp(0x24);
    m.jmp_rotulo("tempo_escreve");
    m.rotulo("tempo_dezena");
    m.lda_imm(0x39);
    m.sta_zp(0x24);
    m.lda_zp(0x23);
    m.emitir(&[0x18, 0x69, 0xff]);
    m.sta_zp(0x23);
    m.rotulo("tempo_escreve");
    escrever_texto_ram(m, 0x2089, &[0x23, 0x24]);
    m.rotulo("tempo_pronto");
    troca_banco(m);
    // Restaura controle/rolagem: cena rola em X, HUD fixo no split
    // conceitual (a detecção usa estabilidade + contraste).
    m.lda_imm(0x80);
    m.sta_abs(0x2000);
    m.inc_zp(0x25);
    m.lda_zp(0x25);
    m.sta_abs(0x2005);
    m.lda_imm(0);
    m.sta_abs(0x2005);
    m.pla();
    m.tay();
    m.pla();
    m.tax();
    m.pla();
    m.rti();
    subrotinas_comuns(m, false);
}

fn escrever_texto_ram(m: &mut Montador, endereco: u16, enderecos: &[u8]) {
    m.lda_imm((endereco >> 8) as u8);
    m.sta_abs(0x2006);
    m.lda_imm(endereco as u8);
    m.sta_abs(0x2006);
    for &zp in enderecos {
        m.lda_zp(zp);
        m.sta_abs(0x2007);
    }
}

fn troca_uxrom(m: &mut Montador) {
    m.lda_zp(0x10);
    m.and_imm(0x1f);
    m.bne("troca_pronta");
    m.inc_zp(0x12);
    m.lda_zp(0x12);
    m.cmp_imm(3);
    m.bne("troca_banco_ok");
    m.lda_imm(0);
    m.sta_zp(0x12);
    m.rotulo("troca_banco_ok");
    m.sta_abs(0xbfff);
    m.jsr_abs(0x8000);
    m.rotulo("troca_pronta");
}

fn troca_cnrom(m: &mut Montador) {
    m.lda_zp(0x10);
    m.and_imm(0x1f);
    m.bne("troca_pronta");
    m.inc_zp(0x12);
    m.lda_zp(0x12);
    m.and_imm(0x03);
    m.sta_zp(0x12);
    m.sta_abs(0xbfff);
    m.rotulo("troca_pronta");
}

/// UxROM com HUD: CHR RAM com fonte, cena rolando, troca PRG.
pub fn rom_uxrom_hud() -> Vec<u8> {
    let mut prg = vec![0u8; 64 * 1024];
    for banco in 0..3u8 {
        por(&mut prg, banco as usize, 0x8000, &rotina_banco_comutavel(banco));
        por(&mut prg, banco as usize, 0x8100, &[0x16 + banco, 0xb0 + banco]);
        por(&mut prg, banco as usize, 0xbfff, &[0xff]);
    }
    let mut m = Montador::novo(0xc000);
    programa_hud(&mut m, true, troca_uxrom);
    let nmi = m.endereco("nmi");
    let codigo = m.finalizar();
    assert!(codigo.len() < 0x600, "codigo UxROM HUD estourou: {}", codigo.len());
    por(&mut prg, 3, 0xc000, &codigo);
    por(&mut prg, 3, 0xc500, &PALETA);
    por(&mut prg, 3, 0xc600, &tiles_fonte(0));
    vetores(&mut prg, nmi, 0xc000);
    let mut bytes = cabecalho(2, 4, 0);
    bytes.extend_from_slice(&prg);
    bytes
}

/// CNROM com HUD: fonte por banco CHR, troca muda glifo sem mudar índice.
pub fn rom_cnrom_hud() -> Vec<u8> {
    let mut prg = vec![0u8; 32 * 1024];
    por(&mut prg, 0, 0xbfff, &[0xff]);
    let mut m = Montador::novo(0xc000);
    programa_hud(&mut m, false, troca_cnrom);
    let nmi = m.endereco("nmi");
    let codigo = m.finalizar();
    assert!(codigo.len() < 0x600, "codigo CNROM HUD estourou: {}", codigo.len());
    por(&mut prg, 1, 0xc000, &codigo);
    por(&mut prg, 1, 0xc500, &PALETA);
    vetores(&mut prg, nmi, 0xc000);
    let mut chr = vec![0u8; 32 * 1024];
    for banco in 0..4u8 {
        let fonte = tiles_fonte(banco);
        let base = banco as usize * 8 * 1024;
        chr[base..base + fonte.len()].copy_from_slice(&fonte);
        chr[base + 0x1000..base + 0x1000 + fonte.len()].copy_from_slice(&fonte);
    }
    let mut bytes = cabecalho(3, 2, 4);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&chr);
    bytes
}

/// ROM sintetica de enfase/cinza (etapa 13, mapper 0): cena solida
/// colorida e o NMI alterna a mascara $2001 a cada 32 quadros entre
/// normal ($1E), enfase no vermelho ($3E), enfase no azul ($9E) e
/// cinza ($1F). Prova generica de que enfase/cinza nao sao mais
/// ignorados no runtime gerado.
pub fn rom_enfase() -> Vec<u8> {
    let mut prg = vec![0u8; 32 * 1024];
    let mut m = Montador::novo(0xc000);
    m.rotulo("reset");
    prologo_reset(&mut m);
    m.jsr_rotulo("enviar_paleta");
    m.jsr_rotulo("limpar_nametable");
    m.jsr_rotulo("desenhar_cena");
    ligar_e_laco(&mut m);
    nmi_abre(&mut m);
    m.inc_zp(0x12);
    m.lda_zp(0x12);
    m.and_imm(0x03);
    m.tax();
    m.lda_abs_x(0xc600); // tabela de mascaras
    m.sta_abs(0x2001);
    nmi_fecha(&mut m);
    subrotinas_comuns(&mut m, false);
    let nmi = m.endereco("nmi");
    let codigo = m.finalizar();
    assert!(codigo.len() < 0x400, "codigo enfase estourou: {}", codigo.len());
    por(&mut prg, 1, 0xc000, &codigo);
    por(&mut prg, 1, 0xc500, &PALETA);
    por(&mut prg, 1, 0xc600, &[0x1e, 0x3e, 0x9e, 0x1f]);
    vetores(&mut prg, nmi, 0xc000);
    let mut chr = vec![0u8; 8 * 1024];
    let tiles: Vec<u8> = tiles_cena().into_iter().flatten().collect();
    chr[..tiles.len()].copy_from_slice(&tiles);
    chr[0x1000..0x1000 + tiles.len()].copy_from_slice(&tiles);
    let mut bytes = cabecalho(0, 2, 1);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&chr);
    bytes
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::interpretador_ir::MaquinaIr;
    use crate::ir_semantica::elevar;
    use crate::oraculo::Oraculo;

    /// Diferencial integral oráculo × IR por 400 quadros, com prova
    /// de que o estado do mapper mudou no caminho.
    fn diferencial(bytes: &[u8], nome: &str) -> (Vec<crate::QuadroReferencia>, ines::Rom) {
        let rom = ines::analisar(bytes).unwrap();
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let referencia = oraculo.executar_quadros(400, |_| 0);
        let trace = oraculo.trace().clone();
        let programa = elevar(&rom, Some(&trace)).unwrap();
        assert_eq!(
            programa.relatorio.executadas_elevadas,
            programa.relatorio.instrucoes_executadas_no_trace,
            "{nome}: nem tudo que executou elevou"
        );
        let mut maquina = MaquinaIr::novo(&rom, programa).unwrap();
        for (indice, esperado) in referencia.iter().enumerate() {
            let obtido = maquina.executar_quadro().unwrap();
            assert_eq!(&obtido, esperado, "{nome}: divergencia no quadro {indice}");
        }
        (referencia, rom)
    }

    #[test]
    fn uxrom_diferencial_e_troca_de_banco() {
        let (quadros, _rom) = diferencial(&rom_uxrom(), "UxROM");
        let bancos: std::collections::BTreeSet<u16> =
            quadros.iter().map(|q| q.bancos_prg.0).collect();
        assert_eq!(bancos, [0, 1, 2].into_iter().collect(), "bancos comutaveis visitados");
        assert!(quadros.iter().all(|q| q.bancos_prg.1 == 3), "fixo e o ultimo");
        let ultimo = quadros.last().unwrap();
        // Cada rotina de banco contou visitas e deixou o marcador.
        for banco in 0..3usize {
            assert!(ultimo.ram[0x30 + banco] > 0, "banco {banco} sem visita");
            assert_eq!(ultimo.ram[0x40 + banco], 0xb0 + banco as u8);
        }
    }

    #[test]
    fn cnrom_diferencial_e_troca_de_chr() {
        let (quadros, _rom) = diferencial(&rom_cnrom(), "CNROM");
        let bancos: std::collections::BTreeSet<u16> =
            quadros.iter().map(|q| q.bancos_chr_4k.0 / 2).collect();
        assert_eq!(bancos, [0, 1, 2, 3].into_iter().collect(), "bancos CHR visitados");
        let ultimo = quadros.last().unwrap();
        for banco in 0..4usize {
            assert!(ultimo.ram[0x30 + banco] > 0, "CHR {banco} sem visita");
        }
    }

    #[test]
    fn mmc1_diferencial_serial_e_modos() {
        let (quadros, _rom) = diferencial(&rom_mmc1(), "MMC1");
        let prg: std::collections::BTreeSet<u16> =
            quadros.iter().map(|q| q.bancos_prg.0).collect();
        assert_eq!(prg, [0, 1, 2].into_iter().collect(), "PRG comutavel visitado");
        assert!(quadros.iter().all(|q| q.bancos_prg.1 == 3), "fixo-alto");
        let chr: std::collections::BTreeSet<u16> =
            quadros.iter().map(|q| q.bancos_chr_4k.0).collect();
        assert_eq!(chr, [0, 1, 2, 3].into_iter().collect(), "CHR0 4K visitado");
        assert!(quadros.iter().all(|q| q.bancos_chr_4k.1 == 1), "CHR1 fixo no banco 1");
    }

    #[test]
    fn conflito_de_barramento_uxrom_cnrom() {
        // UxROM: escrever 2 em $8000, onde o byte e LDA# ($A9):
        // efetivo 2 & $A9 = 0, banco nao muda. Em $BFFF ($FF) muda.
        let rom = ines::analisar(&rom_uxrom()).unwrap();
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        oraculo.escrever_barramento(0x8000, 2);
        assert_eq!(oraculo.bancos_prg().0, 0);
        oraculo.escrever_barramento(0xbfff, 2);
        assert_eq!(oraculo.bancos_prg().0, 2);
        // CNROM idem para o banco CHR.
        let rom = ines::analisar(&rom_cnrom()).unwrap();
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        oraculo.escrever_barramento(0xc000, 3);
        assert_eq!(oraculo.bancos_chr_4k().0, 0, "byte em $C000 e SEI ($78): 3 & $78 = 0");
        oraculo.escrever_barramento(0xbfff, 3);
        assert_eq!(oraculo.bancos_chr_4k(), (6, 7));
    }

    #[test]
    fn mmc1_serial_reset_e_modos_prg() {
        let rom = ines::analisar(&rom_mmc1()).unwrap();
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let escrever_serial = |oraculo: &mut Oraculo, endereco: u16, valor: u8| {
            for i in 0..5 {
                oraculo.escrever_barramento(endereco, (valor >> i) & 1);
            }
        };
        // PRG banco 2 em modo fixo-alto (reset).
        escrever_serial(&mut oraculo, 0xe000, 2);
        assert_eq!(oraculo.bancos_prg(), (2, 3));
        // Controle modo 32K (bits 2-3 = 00) + vertical: par 2/3.
        escrever_serial(&mut oraculo, 0x8000, 0x02);
        assert_eq!(oraculo.bancos_prg(), (2, 3));
        escrever_serial(&mut oraculo, 0xe000, 1);
        assert_eq!(oraculo.bancos_prg(), (0, 1), "32K ignora o bit0");
        // Modo fixo-baixo (bits 2-3 = 10): banco 0 em $8000.
        escrever_serial(&mut oraculo, 0x8000, 0x0a);
        assert_eq!(oraculo.bancos_prg(), (0, 1));
        // Bit7 reseta o serial e forca fixo-alto.
        oraculo.escrever_barramento(0x8000, 0x80);
        assert_eq!(oraculo.bancos_prg(), (1, 3));
        // CHR 8K (controle bit4=0): CHR0=2 -> bancos 4K 2/3.
        escrever_serial(&mut oraculo, 0xa000, 2);
        assert_eq!(oraculo.bancos_chr_4k(), (2, 3));
    }

    #[test]
    fn sinteticas_hud_detectadas_e_diferencial_apresentacao() {
        for (bytes, nome) in [(rom_uxrom_hud(), "UxROM HUD"), (rom_cnrom_hud(), "CNROM HUD")] {
            let rom = ines::analisar(&bytes).unwrap();
            let resolvido = perfil::resolver_automatico(&rom);
            let amostras = crate::apresentacao::coletar_amostras(&rom, &resolvido, 900).unwrap();
            let analise = crate::apresentacao::analisar(&amostras, &resolvido.perfil);
            let hud = analise
                .melhor_hud(crate::apresentacao::Nivel::Provado)
                .unwrap_or_else(|| panic!("{nome}: HUD nao provado\n{}", analise.relatorio()));
            assert!(hud.suportado_runtime, "{nome}: HUD sem suporte runtime");
            assert!(hud.campos.len() >= 5, "{nome}: campos {:?}", hud.campos);
            let diferencial = crate::apresentacao::diferencial_apresentacao(&amostras, hud);
            assert_eq!(diferencial.divergencias, 0, "{nome}: diferencial apresentacao");
            assert!(diferencial.amostras_comparadas > 100, "{nome}: amostras {}", diferencial.amostras_comparadas);
        }
    }
}
