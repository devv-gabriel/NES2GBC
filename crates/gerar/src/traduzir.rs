// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Traducao opcode a opcode com estado residente em registradores (0.5.4).
//!
//! Invariante global: sempre que codigo traduzido executa, os
//! registradores do SM83 guardam o estado do 6502 — B = A, C = X,
//! D = Y, E = P. A e HL sao rascunho. S continua na HRAM (ESTADO_S).
//! As copias ESTADO_A/X/Y/P na HRAM sao so diagnostico do boot e da
//! armadilha; nao sao atualizadas opcode a opcode.
//!
//! Quem mantem a invariante:
//! - boot inicializa B/C/D/E antes de despachar para o RESET;
//! - toda rotina do runtime chamada do codigo traduzido preserva
//!   BC/DE (ler/escrever memoria ja empilhavam; ler_ppu/ler_io e
//!   escrever_ppu/escrever_io sao chamados com push/pop aqui;
//!   ler_rom_direto e o despachante usam TEMP na HRAM, nao B/E);
//! - verificar_interrupcao preserva BC/DE ao redor de
//!   aplicar_video/amostrar_joypad e entrega o NMI com P vindo de E
//!   (o manipulador e codigo traduzido, entao a residencia continua;
//!   o RTI restaura P em E e volta pelo despachante);
//! - as interrupcoes do GBC (VBlank/STAT) so tocam A, e o caminho de
//!   apresentacao do VBlank empilha BC/DE/HL.
//!
//! Flags preguiçosas, com prova: `flags_mortas` (calculado em lib.rs)
//! so e verdadeiro quando toda flag que a instrucao define e
//! sobrescrita, em sequencia reta que cai direto, antes de qualquer
//! leitura de flags e antes da proxima fronteira de NMI/controle.
//! Nesse caso materializar em E e pulado; em qualquer ponto
//! observavel (desvio, PHP, ADC/SBC/ROL/ROR lendo carry, fronteira
//! onde o manipulador de NMI pode empilhar P, chamada, retorno) E
//! esta exato. A liveness de CFG da IR sozinha nao basta para isso:
//! ela nao modela o manipulador de NMI como leitor de P nas
//! fronteiras, e foi esse o furo da tentativa revertida antes.

use std::collections::BTreeMap;

use descobrir::Local;
use ir::InstrucaoIr;
use mos6502::{Mnemonico, ModoEndereco};

use crate::estado::*;
use crate::montador::*;

// Registradores residentes do estado 6502 no SM83.
const REG_A6502: u8 = REG_B;
const REG_X6502: u8 = REG_C;
const REG_Y6502: u8 = REG_D;
const REG_P6502: u8 = REG_E;

pub struct Contexto {
    /// (banco MBC5, endereco GBC) de cada instrucao traduzida.
    pub mapa: BTreeMap<Local, (u8, u16)>,
    /// Banco MBC5 onde esta instrucao traduzida vai morar.
    pub banco_atual: u8,
    /// A proxima instrucao traduzida e a seguinte, no mesmo banco:
    /// cair direto nao emite salto.
    pub cair_direto: bool,
    /// Rotulos do runtime resolvidos.
    pub runtime: BTreeMap<String, u16>,
    pub vetor_irq: u16,
    /// Bancos MBC5 da PRG ($8000 e $C000), para leitura direta de ROM.
    pub banco_prg0: u8,
    pub banco_prg1: u8,
    /// Verificar NMI na fronteira desta instrucao (transferencia de
    /// controle ou inicio de bloco); em sequencia reta a verificacao
    /// espera a proxima transferencia, como um bloco basico.
    pub fronteira: bool,
    /// Todas as flags definidas por esta instrucao sao sobrescritas
    /// antes de qualquer leitura/fronteira (ver cabecalho do modulo):
    /// a materializacao em E pode ser pulada sem mudar a semantica.
    pub flags_mortas: bool,
    /// PRG de 16 KiB copiada nos bancos 1,5,6,7 da WRAM no boot (o
    /// banco 4 e da faixa comprimida): leitura
    /// de ROM inline via FF70, sem call nem troca de banco MBC5.
    pub rom_em_wram: bool,
}

impl Contexto {
    fn rotina(&self, nome: &str) -> u16 {
        *self
            .runtime
            .get(nome)
            .unwrap_or_else(|| panic!("rotina do runtime ausente: {nome}"))
    }

    fn destino(&self, local: Local, endereco_nes: u16) -> Option<(u8, u16)> {
        // Mesmo banco fisico do local atual; em NROM de 32 KiB o banco
        // muda na fronteira $C000, em 16 KiB tudo e o banco 0.
        let banco = if local.banco == 0 && endereco_nes >= 0xc000 && self.mapa.keys().any(|l| l.banco == 1) {
            1
        } else if endereco_nes < 0xc000 && local.banco == 1 {
            0
        } else {
            local.banco
        };
        self.mapa
            .get(&Local { banco, endereco: endereco_nes })
            .copied()
            .or_else(|| {
                // Espelho de 16 KiB canonizado para a janela alta.
                self.mapa
                    .get(&Local { banco: 0, endereco: endereco_nes | 0x4000 })
                    .copied()
            })
    }
}

fn chamar(m: &mut Montador, ctx: &Contexto, rotina: &str) {
    m.call(ctx.rotina(rotina));
}

/// Chama rotina do runtime que destroi BC/DE (PPU/IO diretos),
/// preservando o estado residente. A de retorno sobrevive aos pops.
fn chamar_preservando_estado(m: &mut Montador, ctx: &Contexto, rotina: &str) {
    m.push_bc();
    m.push_de();
    chamar(m, ctx, rotina);
    m.pop_de();
    m.pop_bc();
}

/// Salta para o destino traduzido se ele foi descoberto; senao vai pelo
/// despachante (que para de forma visivel se o endereco nao existe).
/// Nao toca BC/DE: a residencia atravessa saltos e bancos.
fn saltar_para(m: &mut Montador, ctx: &Contexto, local: Local, endereco_nes: u16) {
    match ctx.destino(local, endereco_nes) {
        Some((banco, endereco_gbc)) if banco == ctx.banco_atual => m.jp(endereco_gbc),
        Some((banco, endereco_gbc)) => {
            m.ld_r_imm(REG_A, banco);
            m.ld_hl_imm(endereco_gbc);
            m.jp(ctx.rotina("trampolim_banco"));
        }
        None => {
            m.ld_hl_imm(endereco_nes);
            m.jp(ctx.rotina("despachar"));
        }
    }
}

fn proximo_endereco(instrucao: &InstrucaoIr) -> u16 {
    instrucao
        .local
        .endereco
        .wrapping_add(instrucao.original.tamanho as u16)
}

/// Como o operando de memoria e acessado. A regiao conhecida na
/// traducao dispensa a rotina generica de mapa de memoria.
#[derive(Clone, Copy, PartialEq)]
enum Acesso {
    /// HL ja e o endereco no GBC (RAM $C000, SRAM $A000): ld (hl) direto.
    Direto,
    /// HL e a janela $4000 do banco da PRG indicado: troca o banco,
    /// le, restaura o banco do codigo. Escrita em ROM nao faz nada
    /// (mapper 0 nao tem registrador).
    Rom(u8),
    /// HL e o endereco do NES: atalho de RAM inline e, fora dela, a
    /// rotina generica (PPU/APU/joypad tem efeito colateral).
    Generico,
}

fn acesso(ctx: &Contexto, instrucao: &InstrucaoIr) -> Acesso {
    let base = instrucao.original.operando;
    match instrucao.original.modo {
        ModoEndereco::PaginaZero | ModoEndereco::PaginaZeroX | ModoEndereco::PaginaZeroY => {
            Acesso::Direto
        }
        ModoEndereco::Absoluto => {
            if base < 0x2000 || (0x6000..0x8000).contains(&base) {
                Acesso::Direto
            } else if base >= 0x8000 {
                Acesso::Rom(banco_rom(ctx, base))
            } else {
                Acesso::Generico
            }
        }
        ModoEndereco::AbsolutoX | ModoEndereco::AbsolutoY => {
            // Direto so se base+indice nao cruza regiao nem o espelho
            // da RAM (o deslocamento dentro dos 2 KiB nao pode passar
            // de $7FF, senao HL cairia no estado da CPU em $C800).
            if base < 0x2000 && (base & 0x07ff) <= 0x06ff {
                Acesso::Direto
            } else if (0x6000..=0x7f00).contains(&base) {
                Acesso::Direto
            } else if base >= 0x8000
                && base <= 0xff00
                && !(base < 0xc000 && base > 0xbf00)
                && !(ctx.rom_em_wram && (base & 0x0fff) > 0x0f00)
            {
                Acesso::Rom(banco_rom(ctx, base))
            } else {
                Acesso::Generico
            }
        }
        _ => Acesso::Generico,
    }
}

/// Banco da leitura de ROM: WRAM 1,5,6,7 (PRG 16 KiB espelhada,
/// bit14 ignorado; banco 4 e da faixa comprimida) ou banco MBC5.
fn banco_rom(ctx: &Contexto, base: u16) -> u8 {
    if ctx.rom_em_wram {
        let trecho = ((base & 0x3fff) >> 12) as u8;
        if trecho == 0 { 1 } else { 4 + trecho }
    } else if base < 0xc000 {
        ctx.banco_prg0
    } else {
        ctx.banco_prg1
    }
}

/// Base do operando ja mapeada para o GBC, conforme o acesso.
fn base_mapeada(ctx: &Contexto, instrucao: &InstrucaoIr) -> u16 {
    let base = instrucao.original.operando;
    match acesso(ctx, instrucao) {
        Acesso::Direto => {
            if base < 0x2000 {
                RAM_NES | (base & 0x07ff)
            } else {
                0xa000 | (base & 0x1fff) // SRAM $6000-$7FFF
            }
        }
        Acesso::Rom(_) if ctx.rom_em_wram => 0xd000 | (base & 0x0fff),
        Acesso::Rom(_) => 0x4000 | (base & 0x3fff),
        Acesso::Generico => base,
    }
}

/// Le byte da copia da PRG na WRAM: HL ja e $D000|(endereco&$0FFF) e
/// `banco` e o banco WRAM (1,5,6,7). DI/EI porque a interrupcao de
/// VBlank troca FF70 na apresentacao e restaura para 1, nao para o
/// banco da PRG. A volta com o valor; preserva BC/DE/HL.
fn ler_rom_wram(m: &mut Montador, banco: u8) {
    m.di();
    m.ld_r_imm(REG_A, banco);
    m.ldh_imm_a(0x70);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_mem_a(TEMP0);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ei();
    m.ld_a_mem(TEMP0);
}

/// HL += A, sem tocar BC/DE (DE guarda Y/P residentes).
fn somar_a_em_hl(m: &mut Montador) {
    let sem_carry = m.rotulo_local("soma_hl_sem_carry");
    m.add_a_r(REG_L);
    m.ld_r_r(REG_L, REG_A);
    m.jr_cond_rotulo(COND_NC, &sem_carry);
    m.inc_r(REG_H);
    m.rotulo(&sem_carry);
}

/// HL = endereco efetivo do operando, ja mapeado quando o acesso e
/// direto/ROM e no espaco do NES quando e generico. Destroi A.
fn endereco_efetivo(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr) {
    let operando = instrucao.original.operando;
    match instrucao.original.modo {
        ModoEndereco::PaginaZero => m.ld_hl_imm(RAM_NES | operando),
        ModoEndereco::PaginaZeroX => {
            m.ld_r_r(REG_A, REG_X6502);
            m.add_a_imm(operando as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
        }
        ModoEndereco::PaginaZeroY => {
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_imm(operando as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
        }
        ModoEndereco::Absoluto => m.ld_hl_imm(base_mapeada(ctx, instrucao)),
        ModoEndereco::AbsolutoX => {
            m.ld_hl_imm(base_mapeada(ctx, instrucao));
            m.ld_r_r(REG_A, REG_X6502);
            somar_a_em_hl(m);
        }
        ModoEndereco::AbsolutoY => {
            m.ld_hl_imm(base_mapeada(ctx, instrucao));
            m.ld_r_r(REG_A, REG_Y6502);
            somar_a_em_hl(m);
        }
        ModoEndereco::IndiretoX => {
            // Ponteiro na pagina zero com wrap: (zp+X) e (zp+X+1).
            m.ld_r_r(REG_A, REG_X6502);
            m.add_a_imm(operando as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
            m.ld_r_r(REG_A, REG_HL);
            m.inc_r(REG_L);
            m.ld_r_r(REG_H, REG_HL);
            m.ld_r_r(REG_L, REG_A);
        }
        ModoEndereco::IndiretoY => {
            m.ld_r_imm(REG_L, operando as u8);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
            m.ld_r_r(REG_A, REG_HL);
            m.inc_r(REG_L);
            m.ld_r_r(REG_H, REG_HL);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_r(REG_A, REG_Y6502);
            somar_a_em_hl(m);
        }
        outro => panic!("modo sem endereco efetivo: {outro:?}"),
    }
}

/// A = byte no endereco efetivo (HL ja calculado). Destroi A; preserva
/// BC/DE sempre e HL quando `preservar_hl` (INC/DEC e shifts escrevem
/// de volta no mesmo endereco).
fn ler_efetivo(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr, preservar_hl: bool) {
    match acesso(ctx, instrucao) {
        Acesso::Direto => m.ld_r_r(REG_A, REG_HL),
        Acesso::Rom(banco) if ctx.rom_em_wram => ler_rom_wram(m, banco),
        Acesso::Rom(banco) => {
            // A troca de banco nao pode ser inline: o codigo traduzido
            // mora na janela $4000-$7FFF e trocar o banco troca o
            // codigo sob o PC (o retorno desliza pelos dados da PRG).
            // A rotina no banco 0 troca, le e restaura, preservando
            // BC/DE/HL (usa TEMP0 na HRAM).
            m.ld_r_imm(REG_A, banco);
            chamar(m, ctx, "ler_rom_direto");
        }
        Acesso::Generico if !preservar_hl
            && instrucao.original.modo == ModoEndereco::Absoluto
            && (0x2000..0x4000).contains(&instrucao.original.operando) =>
        {
            chamar_preservando_estado(m, ctx, "ler_ppu");
        }
        Acesso::Generico if !preservar_hl
            && instrucao.original.modo == ModoEndereco::Absoluto
            && (0x4000..0x4020).contains(&instrucao.original.operando) =>
        {
            chamar_preservando_estado(m, ctx, "ler_io");
        }
        Acesso::Generico => {
            // Atalhos inline por faixa do endereco dinamico: RAM
            // espelhada, SRAM e ROM (tabela via ponteiro e o caso
            // quente do (zp),Y); so PPU/APU/expansao vai para a
            // rotina generica (ler_memoria preserva BC/DE/HL).
            let rotulo_ram = m.rotulo_local("ler_ram");
            let rotulo_sram = m.rotulo_local("ler_sram");
            let rotulo_generico = m.rotulo_local("ler_generico");
            let rotulo_fim = m.rotulo_local("ler_fim");
            m.ld_r_r(REG_A, REG_H);
            m.cp_imm(0x20);
            m.jr_cond_rotulo(COND_C, &rotulo_ram);
            m.cp_imm(0x60);
            m.jr_cond_rotulo(COND_C, &rotulo_generico);
            m.cp_imm(0x80);
            m.jr_cond_rotulo(COND_C, &rotulo_sram);
            if ctx.rom_em_wram {
                // ROM $8000-$FFFF espelhada na WRAM: banco 1,5,6,7
                // pelos bits 12-13 (4 e da faixa), janela $D000.
                // DI/EI pelo FF70 (ver ler_rom_wram).
                if preservar_hl {
                    m.push_hl();
                }
                m.ld_r_r(REG_A, REG_H);
                m.and_imm(0x3f);
                m.srl_r(REG_A);
                m.srl_r(REG_A);
                m.srl_r(REG_A);
                m.srl_r(REG_A);
                m.add_a_imm(4);
                // Trecho 0 mora no banco 1, nao no 4 (faixa).
                let rotulo_banco_prg = m.rotulo_local("ler_rom_banco_prg");
                m.cp_imm(4);
                m.jr_cond_rotulo(COND_NZ, &rotulo_banco_prg);
                m.ld_r_imm(REG_A, 1);
                m.rotulo(&rotulo_banco_prg);
                m.push_af();
                m.ld_r_r(REG_A, REG_H);
                m.and_imm(0x0f);
                m.or_imm(0xd0);
                m.ld_r_r(REG_H, REG_A);
                m.pop_af();
                m.di();
                m.ldh_imm_a(0x70);
                m.ld_r_r(REG_A, REG_HL);
                m.ld_mem_a(TEMP0);
                m.ld_r_imm(REG_A, 1);
                m.ldh_imm_a(0x70);
                m.ei();
                m.ld_a_mem(TEMP0);
                if preservar_hl {
                    m.pop_hl();
                }
                m.jr_rotulo(&rotulo_fim);
            }
            // ROM $8000-$FFFF: janela $4000 do banco da PRG.
            if preservar_hl {
                m.push_hl();
            }
            let rotulo_alto = m.rotulo_local("ler_rom_alto");
            let rotulo_transf = m.rotulo_local("ler_rom_transf");
            m.bit_r(6, REG_H);
            m.jr_cond_rotulo(COND_NZ, &rotulo_alto);
            m.ld_r_imm(REG_A, ctx.banco_prg0);
            m.jr_rotulo(&rotulo_transf);
            m.rotulo(&rotulo_alto);
            m.ld_r_imm(REG_A, ctx.banco_prg1);
            m.rotulo(&rotulo_transf);
            m.push_af();
            m.ld_r_r(REG_A, REG_H);
            m.and_imm(0x3f);
            m.or_imm(0x40);
            m.ld_r_r(REG_H, REG_A);
            m.pop_af();
            chamar(m, ctx, "ler_rom_direto");
            if preservar_hl {
                m.pop_hl();
            }
            m.jr_rotulo(&rotulo_fim);
            m.rotulo(&rotulo_sram);
            if preservar_hl {
                m.push_hl();
            }
            m.add_a_imm(0x40); // $6000-$7FFF -> $A000-$BFFF
            m.ld_r_r(REG_H, REG_A);
            m.ld_r_r(REG_A, REG_HL);
            if preservar_hl {
                m.pop_hl();
            }
            m.jr_rotulo(&rotulo_fim);
            m.rotulo(&rotulo_ram);
            if preservar_hl {
                m.push_hl();
            }
            m.and_imm(0x07);
            m.or_imm((RAM_NES >> 8) as u8);
            m.ld_r_r(REG_H, REG_A);
            m.ld_r_r(REG_A, REG_HL);
            if preservar_hl {
                m.pop_hl();
            }
            m.jr_rotulo(&rotulo_fim);
            m.rotulo(&rotulo_generico);
            chamar(m, ctx, "ler_memoria");
            m.rotulo(&rotulo_fim);
        }
    }
}

/// Grava A no endereco efetivo (HL ja calculado). A volta com o valor
/// gravado e BC/DE sao preservados. Com `preservar_flags`, as flags
/// do SM83 sobrevivem (shifts guardam o carry nelas); o atalho
/// generico destroi flags, entao ele so entra quando ninguem depende
/// delas.
fn escrever_efetivo(
    m: &mut Montador,
    ctx: &Contexto,
    instrucao: &InstrucaoIr,
    preservar_flags: bool,
) {
    match acesso(ctx, instrucao) {
        Acesso::Direto => m.ld_r_r(REG_HL, REG_A),
        Acesso::Rom(_) => {} // escrita em ROM: mapper 0 nao tem registrador
        Acesso::Generico if !preservar_flags
            && instrucao.original.modo == ModoEndereco::Absoluto
            && (0x2000..0x4000).contains(&instrucao.original.operando) =>
        {
            m.ld_mem_a(TEMP1);
            chamar_preservando_estado(m, ctx, "escrever_ppu");
            m.ld_a_mem(TEMP1);
        }
        Acesso::Generico if !preservar_flags
            && instrucao.original.modo == ModoEndereco::Absoluto
            && (0x4000..0x4020).contains(&instrucao.original.operando) =>
        {
            m.ld_mem_a(TEMP1);
            chamar_preservando_estado(m, ctx, "escrever_io");
            m.ld_a_mem(TEMP1);
        }
        Acesso::Generico if preservar_flags => chamar(m, ctx, "escrever_memoria"),
        Acesso::Generico => {
            // Atalhos inline: RAM, SRAM e ROM (escrita nao faz nada,
            // mapper 0 nao tem registrador); PPU/APU/expansao vai
            // para a rotina generica.
            let rotulo_ram = m.rotulo_local("escrever_ram");
            let rotulo_sram = m.rotulo_local("escrever_sram");
            let rotulo_generico = m.rotulo_local("escrever_generico");
            let rotulo_fim = m.rotulo_local("escrever_fim");
            m.ld_mem_a(TEMP1);
            m.ld_r_r(REG_A, REG_H);
            m.cp_imm(0x20);
            m.jr_cond_rotulo(COND_C, &rotulo_ram);
            m.cp_imm(0x60);
            m.jr_cond_rotulo(COND_C, &rotulo_generico);
            m.cp_imm(0x80);
            m.jr_cond_rotulo(COND_NC, &rotulo_fim);
            m.rotulo(&rotulo_sram);
            m.add_a_imm(0x40);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP1);
            m.ld_r_r(REG_HL, REG_A);
            m.jr_rotulo(&rotulo_fim);
            m.rotulo(&rotulo_ram);
            m.and_imm(0x07);
            m.or_imm((RAM_NES >> 8) as u8);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP1);
            m.ld_r_r(REG_HL, REG_A);
            m.jr_rotulo(&rotulo_fim);
            m.rotulo(&rotulo_generico);
            m.ld_a_mem(TEMP1);
            chamar(m, ctx, "escrever_memoria");
            m.rotulo(&rotulo_fim);
            m.ld_a_mem(TEMP1);
        }
    }
}

/// A = valor do operando. HL = endereco efetivo nos modos de memoria.
fn carregar_valor(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr) {
    match instrucao.original.modo {
        ModoEndereco::Imediato => m.ld_r_imm(REG_A, instrucao.original.operando as u8),
        ModoEndereco::Acumulador => m.ld_r_r(REG_A, REG_A6502),
        _ => {
            endereco_efetivo(m, ctx, instrucao);
            ler_efetivo(m, ctx, instrucao, false);
        }
    }
}

/// Operando acessivel sem TEMP0: imediato ou ponteiro direto em HL.
/// Retorna Some(imediato) / None com HL pronto; Err(()) = generico.
fn operando_rapido(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr) -> Result<Option<u8>, ()> {
    match instrucao.original.modo {
        ModoEndereco::Imediato => Ok(Some(instrucao.original.operando as u8)),
        _ if matches!(acesso(ctx, instrucao), Acesso::Direto) => {
            endereco_efetivo(m, ctx, instrucao);
            Ok(None)
        }
        _ => Err(()),
    }
}

/// Funde em E (P residente) os bits de flag que estao em L, limpando
/// antes os bits de `mascara`. Destroi A e L.
fn fundir_flags_de_l(m: &mut Montador, mascara: u8) {
    m.ld_r_r(REG_A, REG_P6502);
    m.and_imm(!mascara);
    m.or_r(REG_L);
    m.ld_r_r(REG_P6502, REG_A);
}

/// Atualiza N/Z em E a partir do resultado que esta em A. Destroi
/// A e HL. Tabela NZ alinhada do runtime: indice = resultado.
fn atualizar_nz_de_a(m: &mut Montador, ctx: &Contexto) {
    if ctx.flags_mortas {
        return;
    }
    let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, alto);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_L, REG_A);
    fundir_flags_de_l(m, 0x82);
}

/// Atualiza N/Z em E a partir do resultado num registrador residente
/// (B/C/D). Destroi A e HL; preserva o registrador.
fn atualizar_nz_de_reg(m: &mut Montador, ctx: &Contexto, registrador: u8) {
    if ctx.flags_mortas {
        return;
    }
    let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
    m.ld_r_r(REG_L, registrador);
    m.ld_r_imm(REG_H, alto);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_L, REG_A);
    fundir_flags_de_l(m, 0x82);
}

/// Apos uma operacao cuja diferenca/resultado esta em A e cujo carry
/// do SM83 ainda e valido (ld nao mexe nas flags): funde N/Z (tabela)
/// e C em E. `carry_invertido` quando o carry do SM83 e emprestimo
/// (CMP/SBC) e o do 6502 e o inverso. Destroi A e HL.
fn atualizar_nzc_de_a(m: &mut Montador, ctx: &Contexto, mascara: u8, carry_invertido: bool) {
    let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, alto);
    m.ld_r_r(REG_A, REG_HL); // bits N/Z; carry do SM83 intacto
    let sem_carry = m.rotulo_local("nzc_sem_carry");
    m.jr_cond_rotulo(
        if carry_invertido { COND_C } else { COND_NC },
        &sem_carry,
    );
    m.or_imm(0x01);
    m.rotulo(&sem_carry);
    m.ld_r_r(REG_L, REG_A);
    fundir_flags_de_l(m, mascara);
}

/// Empilha o valor produzido por `fonte` (que emite ld a,...) na
/// pilha emulada ($C100+S), inline. Destroi A e HL.
fn empilhar_inline(m: &mut Montador, fonte: impl FnOnce(&mut Montador)) {
    m.ld_a_mem(ESTADO_S);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0xc1);
    fonte(m);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.dec_r(REG_A);
    m.ld_mem_a(ESTADO_S);
}

/// Desempilha para A, inline. Destroi HL.
fn desempilhar_a_inline(m: &mut Montador) {
    m.ld_a_mem(ESTADO_S);
    m.inc_r(REG_A);
    m.ld_mem_a(ESTADO_S);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0xc1);
    m.ld_r_r(REG_A, REG_HL);
}

fn definir_flag(m: &mut Montador, ctx: &Contexto, bit: u8, ligar: bool) {
    if ctx.flags_mortas {
        return;
    }
    if ligar {
        m.set_r(bit, REG_P6502);
    } else {
        m.res_r(bit, REG_P6502);
    }
}

pub fn traduzir(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr) {
    let local = instrucao.local;
    let original = instrucao.original;
    // Fronteira do opcode barata: so chama a rotina se houver VBlank
    // pendente. O caminho comum custa ld/or/jr, nao call+retorno.
    if ctx.fronteira {
        let rotulo_sem_nmi = m.rotulo_local("sem_nmi");
        m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
        m.or_r(REG_A);
        m.jr_cond_rotulo(COND_Z, &rotulo_sem_nmi);
        // Dentro do manipulador, verificar_interrupcao so retorna:
        // com a fila cheia, era chamado centenas de vezes por quadro.
        m.ld_a_mem(EM_NMI);
        m.or_r(REG_A);
        m.jr_cond_rotulo(COND_NZ, &rotulo_sem_nmi);
        m.ld_hl_imm(local.endereco);
        chamar(m, ctx, "verificar_interrupcao");
        m.rotulo(&rotulo_sem_nmi);
    }

    let seguinte = proximo_endereco(instrucao);
    let cair_para_seguinte = |m: &mut Montador| {
        if !ctx.cair_direto {
            saltar_para(m, ctx, local, seguinte);
        }
    };

    match original.mnemonico {
        Mnemonico::Lda | Mnemonico::Ldx | Mnemonico::Ldy => {
            let destino = match original.mnemonico {
                Mnemonico::Lda => REG_A6502,
                Mnemonico::Ldx => REG_X6502,
                _ => REG_Y6502,
            };
            if original.modo == ModoEndereco::Imediato {
                m.ld_r_imm(destino, original.operando as u8);
                atualizar_nz_de_reg(m, ctx, destino);
            } else {
                carregar_valor(m, ctx, instrucao);
                m.ld_r_r(destino, REG_A);
                atualizar_nz_de_a(m, ctx);
            }
            cair_para_seguinte(m);
        }
        Mnemonico::Sta | Mnemonico::Stx | Mnemonico::Sty => {
            endereco_efetivo(m, ctx, instrucao);
            let origem = match original.mnemonico {
                Mnemonico::Sta => REG_A6502,
                Mnemonico::Stx => REG_X6502,
                _ => REG_Y6502,
            };
            m.ld_r_r(REG_A, origem);
            escrever_efetivo(m, ctx, instrucao, false);
            cair_para_seguinte(m);
        }
        Mnemonico::Tax | Mnemonico::Tay | Mnemonico::Txa | Mnemonico::Tya
        | Mnemonico::Tsx | Mnemonico::Txs => {
            match original.mnemonico {
                Mnemonico::Tax => {
                    m.ld_r_r(REG_X6502, REG_A6502);
                    atualizar_nz_de_reg(m, ctx, REG_X6502);
                }
                Mnemonico::Tay => {
                    m.ld_r_r(REG_Y6502, REG_A6502);
                    atualizar_nz_de_reg(m, ctx, REG_Y6502);
                }
                Mnemonico::Txa => {
                    m.ld_r_r(REG_A6502, REG_X6502);
                    atualizar_nz_de_reg(m, ctx, REG_A6502);
                }
                Mnemonico::Tya => {
                    m.ld_r_r(REG_A6502, REG_Y6502);
                    atualizar_nz_de_reg(m, ctx, REG_A6502);
                }
                Mnemonico::Tsx => {
                    m.ld_a_mem(ESTADO_S);
                    m.ld_r_r(REG_X6502, REG_A);
                    atualizar_nz_de_a(m, ctx);
                }
                _ => {
                    // Txs nao mexe nas flags.
                    m.ld_r_r(REG_A, REG_X6502);
                    m.ld_mem_a(ESTADO_S);
                }
            }
            cair_para_seguinte(m);
        }
        Mnemonico::Inx | Mnemonico::Iny | Mnemonico::Dex | Mnemonico::Dey => {
            let registrador = if matches!(original.mnemonico, Mnemonico::Inx | Mnemonico::Dex) {
                REG_X6502
            } else {
                REG_Y6502
            };
            if matches!(original.mnemonico, Mnemonico::Inx | Mnemonico::Iny) {
                m.inc_r(registrador);
            } else {
                m.dec_r(registrador);
            }
            atualizar_nz_de_reg(m, ctx, registrador);
            cair_para_seguinte(m);
        }
        Mnemonico::Inc | Mnemonico::Dec => {
            endereco_efetivo(m, ctx, instrucao);
            ler_efetivo(m, ctx, instrucao, true);
            if original.mnemonico == Mnemonico::Inc {
                m.inc_r(REG_A);
            } else {
                m.dec_r(REG_A);
            }
            escrever_efetivo(m, ctx, instrucao, false);
            atualizar_nz_de_a(m, ctx);
            cair_para_seguinte(m);
        }
        Mnemonico::Adc | Mnemonico::Sbc => {
            let eh_sbc = original.mnemonico == Mnemonico::Sbc;
            if ctx.flags_mortas {
                // So o resultado importa: sem TEMP, sem overflow,
                // sem fundir flags (sobrescritas antes de qualquer
                // leitura/fronteira, por prova em lib.rs).
                match operando_rapido(m, ctx, instrucao) {
                    Ok(Some(imediato)) => {
                        m.ld_r_r(REG_A, REG_P6502);
                        m.rrca();
                        if eh_sbc {
                            m.ccf();
                        }
                        m.ld_r_r(REG_A, REG_A6502);
                        if eh_sbc {
                            m.sbc_a_imm(imediato);
                        } else {
                            m.adc_a_imm(imediato);
                        }
                    }
                    Ok(None) => {
                        m.ld_r_r(REG_A, REG_P6502);
                        m.rrca();
                        if eh_sbc {
                            m.ccf();
                        }
                        m.ld_r_r(REG_A, REG_A6502);
                        if eh_sbc {
                            m.sbc_a_r(REG_HL);
                        } else {
                            m.adc_a_r(REG_HL);
                        }
                    }
                    Err(()) => {
                        carregar_valor(m, ctx, instrucao);
                        m.ld_mem_a(TEMP0);
                        m.ld_r_r(REG_A, REG_P6502);
                        m.rrca();
                        if eh_sbc {
                            m.ccf();
                        }
                        m.ld_hl_imm(TEMP0);
                        m.ld_r_r(REG_A, REG_A6502);
                        if eh_sbc {
                            m.sbc_a_r(REG_HL);
                        } else {
                            m.adc_a_r(REG_HL);
                        }
                    }
                }
                m.ld_r_r(REG_A6502, REG_A);
                cair_para_seguinte(m);
            } else {
                // Operando em TEMP0 (ou imediato), A antigo em TEMP2:
                // o overflow precisa dos dois depois da soma, e HL
                // vira rascunho da tabela NZ.
                let rapido = operando_rapido(m, ctx, instrucao);
                let imediato = match rapido {
                    Ok(Some(imediato)) => Some(imediato),
                    Ok(None) => {
                        m.ld_r_r(REG_A, REG_HL);
                        m.ld_mem_a(TEMP0);
                        None
                    }
                    Err(()) => {
                        carregar_valor(m, ctx, instrucao);
                        m.ld_mem_a(TEMP0);
                        None
                    }
                };
                m.ld_r_r(REG_A, REG_A6502);
                m.ld_mem_a(TEMP2); // A antigo (overflow)
                m.ld_r_r(REG_A, REG_P6502);
                m.rrca();
                if eh_sbc {
                    m.ccf();
                }
                if imediato.is_none() {
                    m.ld_hl_imm(TEMP0);
                }
                m.ld_r_r(REG_A, REG_A6502);
                match imediato {
                    Some(imediato) => {
                        if eh_sbc {
                            m.sbc_a_imm(imediato);
                        } else {
                            m.adc_a_imm(imediato);
                        }
                    }
                    None => {
                        if eh_sbc {
                            m.sbc_a_r(REG_HL);
                        } else {
                            m.adc_a_r(REG_HL);
                        }
                    }
                }
                m.ld_r_r(REG_A6502, REG_A);
                m.ld_mem_a(TEMP1); // resultado
                // N/Z/C em E (mascara inclui V, que entra depois).
                atualizar_nzc_de_a(m, ctx, 0xc3, eh_sbc);
                // Overflow: ADC ((antigo^res)&(operando^res)) / SBC
                // ((antigo^res)&(antigo^operando)), bit7.
                m.ld_a_mem(TEMP2);
                m.xor_r(REG_A6502);
                m.ld_mem_a(TEMP3); // antigo^res
                match imediato {
                    Some(imediato) => {
                        if eh_sbc {
                            m.ld_a_mem(TEMP2);
                        } else {
                            m.ld_a_mem(TEMP1);
                        }
                        m.xor_imm(imediato);
                    }
                    None => {
                        if eh_sbc {
                            m.ld_a_mem(TEMP2);
                        } else {
                            m.ld_a_mem(TEMP1);
                        }
                        m.ld_hl_imm(TEMP0);
                        m.xor_r(REG_HL);
                    }
                }
                m.ld_hl_imm(TEMP3);
                m.and_r(REG_HL);
                m.and_imm(0x80);
                let sem_overflow = m.rotulo_local("sem_overflow");
                m.jr_cond_rotulo(COND_Z, &sem_overflow);
                m.set_r(6, REG_P6502);
                m.rotulo(&sem_overflow);
                cair_para_seguinte(m);
            }
        }
        Mnemonico::And | Mnemonico::Ora | Mnemonico::Eor => {
            match operando_rapido(m, ctx, instrucao) {
                Ok(Some(imediato)) => {
                    m.ld_r_r(REG_A, REG_A6502);
                    match original.mnemonico {
                        Mnemonico::And => m.and_imm(imediato),
                        Mnemonico::Ora => m.or_imm(imediato),
                        _ => m.xor_imm(imediato),
                    }
                }
                Ok(None) => {
                    m.ld_r_r(REG_A, REG_A6502);
                    match original.mnemonico {
                        Mnemonico::And => m.and_r(REG_HL),
                        Mnemonico::Ora => m.or_r(REG_HL),
                        _ => m.xor_r(REG_HL),
                    }
                }
                Err(()) => {
                    carregar_valor(m, ctx, instrucao);
                    m.ld_mem_a(TEMP0);
                    m.ld_hl_imm(TEMP0);
                    m.ld_r_r(REG_A, REG_A6502);
                    match original.mnemonico {
                        Mnemonico::And => m.and_r(REG_HL),
                        Mnemonico::Ora => m.or_r(REG_HL),
                        _ => m.xor_r(REG_HL),
                    }
                }
            }
            m.ld_r_r(REG_A6502, REG_A);
            atualizar_nz_de_a(m, ctx);
            cair_para_seguinte(m);
        }
        Mnemonico::Cmp | Mnemonico::Cpx | Mnemonico::Cpy => {
            // Comparacao so escreve flags: se estao mortas e o
            // operando nao tem efeito colateral, nao emite nada.
            let sem_efeito = matches!(original.modo, ModoEndereco::Imediato)
                || matches!(acesso(ctx, instrucao), Acesso::Direto);
            if !(ctx.flags_mortas && sem_efeito) {
                let registrador = match original.mnemonico {
                    Mnemonico::Cmp => REG_A6502,
                    Mnemonico::Cpx => REG_X6502,
                    _ => REG_Y6502,
                };
                match operando_rapido(m, ctx, instrucao) {
                    Ok(Some(imediato)) => {
                        m.ld_r_r(REG_A, registrador);
                        m.sub_imm(imediato);
                    }
                    Ok(None) => {
                        m.ld_r_r(REG_A, registrador);
                        m.sub_r(REG_HL);
                    }
                    Err(()) => {
                        carregar_valor(m, ctx, instrucao);
                        m.ld_mem_a(TEMP0);
                        m.ld_hl_imm(TEMP0);
                        m.ld_r_r(REG_A, registrador);
                        m.sub_r(REG_HL);
                    }
                }
                if !ctx.flags_mortas {
                    atualizar_nzc_de_a(m, ctx, 0x83, true);
                }
            }
            cair_para_seguinte(m);
        }
        Mnemonico::Bit => {
            let sem_efeito = matches!(acesso(ctx, instrucao), Acesso::Direto);
            if !(ctx.flags_mortas && sem_efeito) {
                // M em TEMP0: N/V vem de M, Z de A&M.
                match operando_rapido(m, ctx, instrucao) {
                    Ok(Some(_)) => unreachable!("BIT nao tem imediato no 6502 oficial"),
                    Ok(None) => {
                        m.ld_r_r(REG_A, REG_HL);
                        m.ld_mem_a(TEMP0);
                    }
                    Err(()) => {
                        carregar_valor(m, ctx, instrucao);
                        m.ld_mem_a(TEMP0);
                    }
                }
                if !ctx.flags_mortas {
                    m.ld_hl_imm(TEMP0);
                    m.ld_r_r(REG_A, REG_A6502);
                    m.and_r(REG_HL); // Z do SM83 = (A&M)==0
                    m.ld_r_imm(REG_L, 0);
                    let sem_z = m.rotulo_local("bit_sem_z");
                    m.jr_cond_rotulo(COND_NZ, &sem_z);
                    m.set_r(1, REG_L);
                    m.rotulo(&sem_z);
                    m.ld_a_mem(TEMP0);
                    m.and_imm(0xc0);
                    m.or_r(REG_L);
                    m.ld_r_r(REG_L, REG_A);
                    fundir_flags_de_l(m, 0xc2);
                }
            }
            cair_para_seguinte(m);
        }
        Mnemonico::Asl | Mnemonico::Lsr | Mnemonico::Rol | Mnemonico::Ror => {
            let acumulador = original.modo == ModoEndereco::Acumulador;
            if acumulador {
                m.ld_r_r(REG_A, REG_A6502);
            } else {
                endereco_efetivo(m, ctx, instrucao);
                ler_efetivo(m, ctx, instrucao, true);
            }
            // ROL/ROR precisam do carry de entrada no SM83; o valor
            // espera em TEMP2 enquanto A vira o carry.
            if matches!(original.mnemonico, Mnemonico::Rol | Mnemonico::Ror) {
                m.ld_mem_a(TEMP2);
                m.ld_r_r(REG_A, REG_P6502);
                m.rrca();
                m.ld_a_mem(TEMP2);
            }
            match original.mnemonico {
                Mnemonico::Asl => m.sla_r(REG_A),
                Mnemonico::Lsr => m.srl_r(REG_A),
                Mnemonico::Rol => m.rl_r(REG_A),
                _ => m.rr_r(REG_A),
            }
            if acumulador {
                m.ld_r_r(REG_A6502, REG_A);
            } else {
                // O carry do shift vive nas flags do SM83: preservar.
                escrever_efetivo(m, ctx, instrucao, true);
            }
            if !ctx.flags_mortas {
                atualizar_nzc_de_a(m, ctx, 0x83, false);
            }
            cair_para_seguinte(m);
        }
        Mnemonico::Pha => {
            empilhar_inline(m, |m| m.ld_r_r(REG_A, REG_A6502));
            cair_para_seguinte(m);
        }
        Mnemonico::Php => {
            empilhar_inline(m, |m| {
                m.ld_r_r(REG_A, REG_P6502);
                m.or_imm(0x30);
            });
            cair_para_seguinte(m);
        }
        Mnemonico::Pla => {
            desempilhar_a_inline(m);
            m.ld_r_r(REG_A6502, REG_A);
            atualizar_nz_de_a(m, ctx);
            cair_para_seguinte(m);
        }
        Mnemonico::Plp => {
            desempilhar_a_inline(m);
            m.and_imm(0xef);
            m.or_imm(0x20);
            m.ld_r_r(REG_P6502, REG_A);
            cair_para_seguinte(m);
        }
        Mnemonico::Clc => { definir_flag(m, ctx, 0, false); cair_para_seguinte(m); }
        Mnemonico::Sec => { definir_flag(m, ctx, 0, true); cair_para_seguinte(m); }
        Mnemonico::Cli => { definir_flag(m, ctx, 2, false); cair_para_seguinte(m); }
        Mnemonico::Sei => { definir_flag(m, ctx, 2, true); cair_para_seguinte(m); }
        Mnemonico::Cld => { definir_flag(m, ctx, 3, false); cair_para_seguinte(m); }
        Mnemonico::Sed => { definir_flag(m, ctx, 3, true); cair_para_seguinte(m); }
        Mnemonico::Clv => { definir_flag(m, ctx, 6, false); cair_para_seguinte(m); }
        Mnemonico::Nop => cair_para_seguinte(m),
        mnemonico if mnemonico.eh_desvio_condicional() => {
            let (bit, tomado_quando_um) = match mnemonico {
                Mnemonico::Bpl => (7, false),
                Mnemonico::Bmi => (7, true),
                Mnemonico::Bvc => (6, false),
                Mnemonico::Bvs => (6, true),
                Mnemonico::Bcc => (0, false),
                Mnemonico::Bcs => (0, true),
                Mnemonico::Bne => (1, false),
                _ => (1, true), // Beq
            };
            let destino = original
                .destino_desvio(local.endereco)
                .expect("desvio relativo sempre tem destino");
            m.bit_r(bit, REG_P6502);
            if ctx.cair_direto {
                // Cair direto e nao emitir salto: o caminho tomado vem
                // primeiro e o nao-tomado pula por cima dele.
                let rotulo_seguinte = m.rotulo_local("desvio_seguinte");
                m.jr_cond_rotulo(
                    if tomado_quando_um { COND_Z } else { COND_NZ },
                    &rotulo_seguinte,
                );
                saltar_para(m, ctx, local, destino);
                m.rotulo(&rotulo_seguinte);
            } else {
                let rotulo_tomado = m.rotulo_local("desvio_tomado");
                m.jr_cond_rotulo(
                    if tomado_quando_um { COND_NZ } else { COND_Z },
                    &rotulo_tomado,
                );
                cair_para_seguinte(m);
                m.rotulo(&rotulo_tomado);
                saltar_para(m, ctx, local, destino);
            }
        }
        Mnemonico::Jmp => {
            if original.modo == ModoEndereco::Indireto {
                // Ponteiro com o bug de pagina do 6502 original.
                m.ld_hl_imm(original.operando);
                chamar(m, ctx, "ler_memoria");
                m.ld_mem_a(TEMP0);
                let alto = (original.operando & 0xff00)
                    | (original.operando.wrapping_add(1) & 0x00ff);
                m.ld_hl_imm(alto);
                chamar(m, ctx, "ler_memoria");
                m.ld_r_r(REG_H, REG_A);
                m.ld_a_mem(TEMP0);
                m.ld_r_r(REG_L, REG_A);
                m.jp(ctx.rotina("despachar"));
            } else {
                saltar_para(m, ctx, local, original.operando);
            }
        }
        Mnemonico::Jsr => {
            let retorno_menos_um = seguinte.wrapping_sub(1);
            empilhar_inline(m, |m| m.ld_r_imm(REG_A, (retorno_menos_um >> 8) as u8));
            empilhar_inline(m, |m| m.ld_r_imm(REG_A, retorno_menos_um as u8));
            saltar_para(m, ctx, local, original.operando);
        }
        Mnemonico::Rts => {
            desempilhar_a_inline(m);
            m.ld_mem_a(TEMP0);
            desempilhar_a_inline(m);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP0);
            m.ld_r_r(REG_L, REG_A);
            m.inc_hl();
            m.jp(ctx.rotina("despachar"));
        }
        Mnemonico::Rti => {
            m.xor_r(REG_A);
            m.ld_mem_a(EM_NMI);
            // Transfere os VBlanks que chegaram dentro do
            // manipulador para NMI_PENDENTE (teto 4): a fronteira do
            // proximo opcode entrega o catch-up.
            let sem_fila = m.rotulo_local("rti_sem_fila");
            let fila_pronta = m.rotulo_local("rti_fila_pronta");
            m.ld_a_mem(NMI_FILA);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_Z, &sem_fila);
            m.ld_mem_a(TEMP2);
            m.xor_r(REG_A);
            m.ld_mem_a(NMI_FILA);
            m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
            m.ld_hl_imm(TEMP2);
            m.add_a_r(REG_HL);
            m.cp_imm(5);
            m.jr_cond_rotulo(COND_C, &fila_pronta);
            m.ld_r_imm(REG_A, 4);
            m.rotulo(&fila_pronta);
            m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
            m.rotulo(&sem_fila);
            desempilhar_a_inline(m);
            m.and_imm(0xef);
            m.or_imm(0x20);
            m.ld_r_r(REG_P6502, REG_A);
            desempilhar_a_inline(m);
            m.ld_mem_a(TEMP0);
            desempilhar_a_inline(m);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP0);
            m.ld_r_r(REG_L, REG_A);
            m.jp(ctx.rotina("despachar"));
        }
        Mnemonico::Brk => {
            let retorno = local.endereco.wrapping_add(2);
            empilhar_inline(m, |m| m.ld_r_imm(REG_A, (retorno >> 8) as u8));
            empilhar_inline(m, |m| m.ld_r_imm(REG_A, retorno as u8));
            empilhar_inline(m, |m| {
                m.ld_r_r(REG_A, REG_P6502);
                m.or_imm(0x30);
            });
            m.set_r(2, REG_P6502); // I = 1
            m.ld_hl_imm(ctx.vetor_irq);
            m.jp(ctx.rotina("despachar"));
        }
        outro => panic!("mnemonico nao traduzido: {outro:?}"),
    }
}
