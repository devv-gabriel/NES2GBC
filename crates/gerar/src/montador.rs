// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Montador SM83 minimo com rotulos e correcoes (fixups).
//!
//! Nao e um assembler de texto: o backend e o runtime emitem bytes por
//! estas funcoes, cada uma correspondendo a uma instrucao SM83 conhecida.
//! Rotulo nao resolvido e erro na finalizacao, nunca um salto silencioso
//! para o endereco errado.

use std::collections::BTreeMap;

pub const REG_B: u8 = 0;
pub const REG_C: u8 = 1;
pub const REG_D: u8 = 2;
pub const REG_E: u8 = 3;
pub const REG_H: u8 = 4;
pub const REG_L: u8 = 5;
pub const REG_HL: u8 = 6; // [HL]
pub const REG_A: u8 = 7;

pub const COND_NZ: u8 = 0;
pub const COND_Z: u8 = 1;
pub const COND_NC: u8 = 2;
pub const COND_C: u8 = 3;

enum Correcao {
    Absoluta { posicao: usize, rotulo: String },
    Relativa { posicao: usize, rotulo: String },
    ByteAlto { posicao: usize, rotulo: String },
}

pub struct Montador {
    pub base: u16,
    pub bytes: Vec<u8>,
    rotulos: BTreeMap<String, u16>,
    correcoes: Vec<Correcao>,
    contador_local: u32,
}

// Emissor SM83: nem todo opcode tem uso no codigo gerado atual; o
// conjunto completo fica como biblioteca do montador.
#[allow(dead_code)]
impl Montador {
    pub fn novo(base: u16) -> Self {
        Self {
            base,
            bytes: Vec::new(),
            rotulos: BTreeMap::new(),
            correcoes: Vec::new(),
            contador_local: 0,
        }
    }

    pub fn aqui(&self) -> u16 {
        self.base.wrapping_add(self.bytes.len() as u16)
    }

    pub fn rotulo(&mut self, nome: &str) {
        let endereco = self.aqui();
        assert!(
            self.rotulos.insert(nome.to_string(), endereco).is_none(),
            "rotulo duplicado: {nome}"
        );
    }

    /// Rotulo local unico para desvios dentro de uma sequencia gerada.
    pub fn rotulo_local(&mut self, prefixo: &str) -> String {
        self.contador_local += 1;
        format!("{prefixo}_{}", self.contador_local)
    }

    pub fn endereco_rotulo(&self, nome: &str) -> Option<u16> {
        self.rotulos.get(nome).copied()
    }

    pub fn finalizar(mut self) -> Result<(Vec<u8>, BTreeMap<String, u16>), String> {
        for correcao in std::mem::take(&mut self.correcoes) {
            match correcao {
                Correcao::Absoluta { posicao, rotulo } => {
                    let endereco = *self
                        .rotulos
                        .get(&rotulo)
                        .ok_or_else(|| format!("rotulo nao definido: {rotulo}"))?;
                    self.bytes[posicao..posicao + 2]
                        .copy_from_slice(&endereco.to_le_bytes());
                }
                Correcao::ByteAlto { posicao, rotulo } => {
                    let endereco = *self
                        .rotulos
                        .get(&rotulo)
                        .ok_or_else(|| format!("rotulo nao definido: {rotulo}"))?;
                    self.bytes[posicao] = (endereco >> 8) as u8;
                }
                Correcao::Relativa { posicao, rotulo } => {
                    let destino = *self
                        .rotulos
                        .get(&rotulo)
                        .ok_or_else(|| format!("rotulo nao definido: {rotulo}"))?;
                    let seguinte = self.base as i32 + posicao as i32 + 1;
                    let deslocamento = destino as i32 - seguinte;
                    if !(-128..=127).contains(&deslocamento) {
                        return Err(format!(
                            "desvio relativo para {rotulo} fora do alcance: {deslocamento}"
                        ));
                    }
                    self.bytes[posicao] = deslocamento as i8 as u8;
                }
            }
        }
        Ok((self.bytes, self.rotulos))
    }

    pub fn emitir(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn byte(&mut self, valor: u8) {
        self.bytes.push(valor);
    }

    pub fn palavra(&mut self, valor: u16) {
        self.bytes.extend_from_slice(&valor.to_le_bytes());
    }

    fn absoluta(&mut self, rotulo: &str) {
        self.correcoes.push(Correcao::Absoluta {
            posicao: self.bytes.len(),
            rotulo: rotulo.to_string(),
        });
        self.palavra(0);
    }

    fn relativa(&mut self, rotulo: &str) {
        self.correcoes.push(Correcao::Relativa {
            posicao: self.bytes.len(),
            rotulo: rotulo.to_string(),
        });
        self.byte(0);
    }

    // ---- controle de fluxo ----
    pub fn nop(&mut self) { self.byte(0x00); }
    pub fn halt(&mut self) { self.byte(0x76); }
    pub fn stop(&mut self) { self.emitir(&[0x10, 0x00]); }
    pub fn di(&mut self) { self.byte(0xf3); }
    pub fn ei(&mut self) { self.byte(0xfb); }
    pub fn ret(&mut self) { self.byte(0xc9); }
    pub fn reti(&mut self) { self.byte(0xd9); }
    pub fn ret_cond(&mut self, cond: u8) { self.byte(0xc0 | (cond << 3)); }

    pub fn jp(&mut self, endereco: u16) {
        self.byte(0xc3);
        self.palavra(endereco);
    }
    pub fn jp_rotulo(&mut self, rotulo: &str) {
        self.byte(0xc3);
        self.absoluta(rotulo);
    }
    pub fn jp_cond(&mut self, cond: u8, endereco: u16) {
        self.byte(0xc2 | (cond << 3));
        self.palavra(endereco);
    }
    pub fn jp_cond_rotulo(&mut self, cond: u8, rotulo: &str) {
        self.byte(0xc2 | (cond << 3));
        self.absoluta(rotulo);
    }
    pub fn jp_hl(&mut self) { self.byte(0xe9); }

    pub fn jr_rotulo(&mut self, rotulo: &str) {
        self.byte(0x18);
        self.relativa(rotulo);
    }
    pub fn jr_cond_rotulo(&mut self, cond: u8, rotulo: &str) {
        self.byte(0x20 | (cond << 3));
        self.relativa(rotulo);
    }

    pub fn call(&mut self, endereco: u16) {
        self.byte(0xcd);
        self.palavra(endereco);
    }
    pub fn call_rotulo(&mut self, rotulo: &str) {
        self.byte(0xcd);
        self.absoluta(rotulo);
    }
    pub fn call_cond_rotulo(&mut self, cond: u8, rotulo: &str) {
        self.byte(0xc4 | (cond << 3));
        self.absoluta(rotulo);
    }

    pub fn push_bc(&mut self) { self.byte(0xc5); }
    pub fn push_de(&mut self) { self.byte(0xd5); }
    pub fn push_hl(&mut self) { self.byte(0xe5); }
    pub fn push_af(&mut self) { self.byte(0xf5); }
    pub fn pop_bc(&mut self) { self.byte(0xc1); }
    pub fn pop_de(&mut self) { self.byte(0xd1); }
    pub fn pop_hl(&mut self) { self.byte(0xe1); }
    pub fn pop_af(&mut self) { self.byte(0xf1); }

    // ---- cargas ----
    pub fn ld_r_r(&mut self, destino: u8, origem: u8) {
        debug_assert!(!(destino == REG_HL && origem == REG_HL));
        self.byte(0x40 | (destino << 3) | origem);
    }
    pub fn ld_r_imm(&mut self, destino: u8, valor: u8) {
        self.byte(0x06 | (destino << 3));
        self.byte(valor);
    }
    pub fn ld_bc_imm(&mut self, valor: u16) { self.byte(0x01); self.palavra(valor); }
    pub fn ld_de_imm(&mut self, valor: u16) { self.byte(0x11); self.palavra(valor); }
    pub fn ld_hl_imm(&mut self, valor: u16) { self.byte(0x21); self.palavra(valor); }
    pub fn ld_sp_imm(&mut self, valor: u16) { self.byte(0x31); self.palavra(valor); }
    pub fn ld_hl_rotulo(&mut self, rotulo: &str) {
        self.byte(0x21);
        self.absoluta(rotulo);
    }
    pub fn ld_bc_rotulo(&mut self, rotulo: &str) {
        self.byte(0x01);
        self.absoluta(rotulo);
    }
    pub fn ld_de_rotulo(&mut self, rotulo: &str) {
        self.byte(0x11);
        self.absoluta(rotulo);
    }
    /// ld r, byte alto do endereco do rotulo (tabela alinhada em 256:
    /// o byte baixo vira o indice, sem soma de 16 bits).
    pub fn ld_r_imm_alto_rotulo(&mut self, destino: u8, rotulo: &str) {
        self.byte(0x06 | (destino << 3));
        self.correcoes.push(Correcao::ByteAlto {
            posicao: self.bytes.len(),
            rotulo: rotulo.to_string(),
        });
        self.byte(0);
    }

    pub fn ld_a_mem(&mut self, endereco: u16) {
        if endereco >= 0xff00 { self.emitir(&[0xf0, endereco as u8]); }
        else { self.byte(0xfa); self.palavra(endereco); }
    }
    pub fn ld_mem_a(&mut self, endereco: u16) {
        if endereco >= 0xff00 { self.emitir(&[0xe0, endereco as u8]); }
        else { self.byte(0xea); self.palavra(endereco); }
    }
    pub fn ld_mem_sp(&mut self, endereco: u16) { self.byte(0x08); self.palavra(endereco); }
    pub fn ld_sp_hl(&mut self) { self.byte(0xf9); }
    pub fn ld_hl_sp_mais(&mut self, deslocamento: i8) {
        self.byte(0xf8);
        self.byte(deslocamento as u8);
    }

    pub fn ldh_a_imm(&mut self, baixo: u8) { self.emitir(&[0xf0, baixo]); }
    pub fn ldh_imm_a(&mut self, baixo: u8) { self.emitir(&[0xe0, baixo]); }
    pub fn ldh_a_c(&mut self) { self.byte(0xf2); }
    pub fn ldh_c_a(&mut self) { self.byte(0xe2); }

    pub fn ld_bc_a(&mut self) { self.byte(0x02); }
    pub fn ld_de_a(&mut self) { self.byte(0x12); }
    pub fn ld_a_bc(&mut self) { self.byte(0x0a); }
    pub fn ld_a_de(&mut self) { self.byte(0x1a); }
    pub fn ld_hl_mais_a(&mut self) { self.byte(0x22); }
    pub fn ld_hl_menos_a(&mut self) { self.byte(0x32); }
    pub fn ld_a_hl_mais(&mut self) { self.byte(0x2a); }
    pub fn ld_a_hl_menos(&mut self) { self.byte(0x3a); }

    // ---- aritmetica/logica ----
    pub fn inc_r(&mut self, reg: u8) { self.byte(0x04 | (reg << 3)); }
    pub fn dec_r(&mut self, reg: u8) { self.byte(0x05 | (reg << 3)); }
    pub fn inc_bc(&mut self) { self.byte(0x03); }
    pub fn inc_de(&mut self) { self.byte(0x13); }
    pub fn inc_hl(&mut self) { self.byte(0x23); }
    pub fn inc_sp(&mut self) { self.byte(0x33); }
    pub fn dec_bc(&mut self) { self.byte(0x0b); }
    pub fn dec_de(&mut self) { self.byte(0x1b); }
    pub fn dec_hl(&mut self) { self.byte(0x2b); }
    pub fn dec_sp(&mut self) { self.byte(0x3b); }
    pub fn add_hl_bc(&mut self) { self.byte(0x09); }
    pub fn add_hl_de(&mut self) { self.byte(0x19); }
    pub fn add_hl_hl(&mut self) { self.byte(0x29); }
    pub fn add_hl_sp(&mut self) { self.byte(0x39); }
    pub fn add_sp_imm(&mut self, valor: i8) { self.emitir(&[0xe8, valor as u8]); }

    fn alu_r(&mut self, base: u8, reg: u8) { self.byte(base | reg); }
    fn alu_imm(&mut self, codigo: u8, valor: u8) { self.emitir(&[codigo, valor]); }

    pub fn add_a_r(&mut self, reg: u8) { self.alu_r(0x80, reg); }
    pub fn adc_a_r(&mut self, reg: u8) { self.alu_r(0x88, reg); }
    pub fn sub_r(&mut self, reg: u8) { self.alu_r(0x90, reg); }
    pub fn sbc_a_r(&mut self, reg: u8) { self.alu_r(0x98, reg); }
    pub fn and_r(&mut self, reg: u8) { self.alu_r(0xa0, reg); }
    pub fn xor_r(&mut self, reg: u8) { self.alu_r(0xa8, reg); }
    pub fn or_r(&mut self, reg: u8) { self.alu_r(0xb0, reg); }
    pub fn cp_r(&mut self, reg: u8) { self.alu_r(0xb8, reg); }

    pub fn add_a_imm(&mut self, v: u8) { self.alu_imm(0xc6, v); }
    pub fn adc_a_imm(&mut self, v: u8) { self.alu_imm(0xce, v); }
    pub fn sub_imm(&mut self, v: u8) { self.alu_imm(0xd6, v); }
    pub fn sbc_a_imm(&mut self, v: u8) { self.alu_imm(0xde, v); }
    pub fn and_imm(&mut self, v: u8) { self.alu_imm(0xe6, v); }
    pub fn xor_imm(&mut self, v: u8) { self.alu_imm(0xee, v); }
    pub fn or_imm(&mut self, v: u8) { self.alu_imm(0xf6, v); }
    pub fn cp_imm(&mut self, v: u8) { self.alu_imm(0xfe, v); }

    pub fn rlca(&mut self) { self.byte(0x07); }
    pub fn rrca(&mut self) { self.byte(0x0f); }
    pub fn rla(&mut self) { self.byte(0x17); }
    pub fn rra(&mut self) { self.byte(0x1f); }
    pub fn cpl(&mut self) { self.byte(0x2f); }
    pub fn scf(&mut self) { self.byte(0x37); }
    pub fn ccf(&mut self) { self.byte(0x3f); }

    // ---- prefixo CB ----
    fn cb(&mut self, codigo: u8) { self.emitir(&[0xcb, codigo]); }
    pub fn rlc_r(&mut self, reg: u8) { self.cb(0x00 | reg); }
    pub fn rrc_r(&mut self, reg: u8) { self.cb(0x08 | reg); }
    pub fn rl_r(&mut self, reg: u8) { self.cb(0x10 | reg); }
    pub fn rr_r(&mut self, reg: u8) { self.cb(0x18 | reg); }
    pub fn sla_r(&mut self, reg: u8) { self.cb(0x20 | reg); }
    pub fn sra_r(&mut self, reg: u8) { self.cb(0x28 | reg); }
    pub fn swap_r(&mut self, reg: u8) { self.cb(0x30 | reg); }
    pub fn srl_r(&mut self, reg: u8) { self.cb(0x38 | reg); }
    pub fn bit_r(&mut self, bit: u8, reg: u8) { self.cb(0x40 | (bit << 3) | reg); }
    pub fn res_r(&mut self, bit: u8, reg: u8) { self.cb(0x80 | (bit << 3) | reg); }
    pub fn set_r(&mut self, bit: u8, reg: u8) { self.cb(0xc0 | (bit << 3) | reg); }
}
