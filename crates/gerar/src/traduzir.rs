//! Traducao opcode a opcode: cada instrucao 6502 vira uma sequencia SM83
//! que opera sobre o estado na memoria. E mais lento que manter A/X/Y em
//! registradores, mas cada opcode tem um molde unico e auditavel, e as
//! flags sao atualizadas por uma rotina central (`atualizar_p`).

use std::collections::BTreeMap;

use descobrir::Local;
use ir::InstrucaoIr;
use mos6502::{Mnemonico, ModoEndereco};

use crate::estado::*;
use crate::montador::*;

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

/// Salta para o destino traduzido se ele foi descoberto; senao vai pelo
/// despachante (que para de forma visivel se o endereco nao existe).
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

/// HL = endereco efetivo do operando de memoria. Destroi A, BC, DE.
fn endereco_efetivo(m: &mut Montador, instrucao: &InstrucaoIr) {
    let operando = instrucao.original.operando;
    match instrucao.original.modo {
        ModoEndereco::PaginaZero => m.ld_hl_imm(operando),
        ModoEndereco::PaginaZeroX => {
            m.ld_a_mem(ESTADO_X);
            m.add_a_imm(operando as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, 0);
        }
        ModoEndereco::PaginaZeroY => {
            m.ld_a_mem(ESTADO_Y);
            m.add_a_imm(operando as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, 0);
        }
        ModoEndereco::Absoluto => m.ld_hl_imm(operando),
        ModoEndereco::AbsolutoX => {
            m.ld_hl_imm(operando);
            m.ld_a_mem(ESTADO_X);
            somar_a_em_hl(m);
        }
        ModoEndereco::AbsolutoY => {
            m.ld_hl_imm(operando);
            m.ld_a_mem(ESTADO_Y);
            somar_a_em_hl(m);
        }
        ModoEndereco::IndiretoX => {
            // Ponteiro na pagina zero com wrap: (zp+X) e (zp+X+1).
            m.ld_a_mem(ESTADO_X);
            m.add_a_imm(operando as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
            m.ld_r_r(REG_E, REG_HL);
            m.inc_r(REG_L);
            m.ld_r_r(REG_D, REG_HL);
            m.ld_r_r(REG_H, REG_D);
            m.ld_r_r(REG_L, REG_E);
        }
        ModoEndereco::IndiretoY => {
            m.ld_r_imm(REG_L, operando as u8);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
            m.ld_r_r(REG_E, REG_HL);
            m.inc_r(REG_L);
            m.ld_r_r(REG_D, REG_HL);
            m.ld_r_r(REG_H, REG_D);
            m.ld_r_r(REG_L, REG_E);
            m.ld_a_mem(ESTADO_Y);
            somar_a_em_hl(m);
        }
        outro => panic!("modo sem endereco efetivo: {outro:?}"),
    }
}

fn somar_a_em_hl(m: &mut Montador) {
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.add_hl_de();
}

/// A = valor do operando. HL = endereco efetivo nos modos de memoria.
fn carregar_valor(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr) {
    match instrucao.original.modo {
        ModoEndereco::Imediato => m.ld_r_imm(REG_A, instrucao.original.operando as u8),
        ModoEndereco::Acumulador => m.ld_a_mem(ESTADO_A),
        _ => {
            endereco_efetivo(m, instrucao);
            chamar(m, ctx, "ler_memoria");
        }
    }
}

/// Atualiza N/Z (e o que a mascara pedir) a partir de A, que ja contem o
/// resultado. Preserva A? Nao: quem chama guarda o resultado antes se
/// precisar. B/C/D/E/HL sao preservados pela rotina.
fn atualizar_flags_de_a(m: &mut Montador, ctx: &Contexto, mascara: u8) {
    m.or_r(REG_A); // Z do SM83 a partir do resultado
    m.push_af();
    m.pop_bc(); // B = resultado, C = flags SM83
    m.ld_r_imm(REG_D, 0);
    m.ld_r_imm(REG_E, mascara);
    chamar(m, ctx, "atualizar_p");
}

fn definir_flag(m: &mut Montador, mascara: u8, ligar: bool) {
    m.ld_a_mem(ESTADO_P);
    if ligar {
        m.or_imm(mascara);
    } else {
        m.and_imm(!mascara);
    }
    m.ld_mem_a(ESTADO_P);
}

pub fn traduzir(m: &mut Montador, ctx: &Contexto, instrucao: &InstrucaoIr) {
    let local = instrucao.local;
    let original = instrucao.original;
    // Fronteira do opcode barata: so chama a rotina se houver VBlank
    // pendente. O caminho comum custa ld/or/jr, nao call+retorno.
    let rotulo_sem_nmi = m.rotulo_local("sem_nmi");
    m.ld_a_mem(NMI_PENDENTE);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, &rotulo_sem_nmi);
    m.ld_hl_imm(local.endereco);
    chamar(m, ctx, "verificar_interrupcao");
    m.rotulo(&rotulo_sem_nmi);

    let seguinte = proximo_endereco(instrucao);
    let cair_para_seguinte = |m: &mut Montador| {
        if !ctx.cair_direto {
            saltar_para(m, ctx, local, seguinte);
        }
    };

    match original.mnemonico {
        Mnemonico::Lda | Mnemonico::Ldx | Mnemonico::Ldy => {
            carregar_valor(m, ctx, instrucao);
            let destino = match original.mnemonico {
                Mnemonico::Lda => ESTADO_A,
                Mnemonico::Ldx => ESTADO_X,
                _ => ESTADO_Y,
            };
            m.ld_mem_a(destino);
            atualizar_flags_de_a(m, ctx, 0x82);
            cair_para_seguinte(m);
        }
        Mnemonico::Sta | Mnemonico::Stx | Mnemonico::Sty => {
            endereco_efetivo(m, instrucao);
            let origem = match original.mnemonico {
                Mnemonico::Sta => ESTADO_A,
                Mnemonico::Stx => ESTADO_X,
                _ => ESTADO_Y,
            };
            m.ld_a_mem(origem);
            chamar(m, ctx, "escrever_memoria");
            cair_para_seguinte(m);
        }
        Mnemonico::Tax | Mnemonico::Tay | Mnemonico::Txa | Mnemonico::Tya
        | Mnemonico::Tsx | Mnemonico::Txs => {
            let (origem, destino, flags) = match original.mnemonico {
                Mnemonico::Tax => (ESTADO_A, ESTADO_X, true),
                Mnemonico::Tay => (ESTADO_A, ESTADO_Y, true),
                Mnemonico::Txa => (ESTADO_X, ESTADO_A, true),
                Mnemonico::Tya => (ESTADO_Y, ESTADO_A, true),
                Mnemonico::Tsx => (ESTADO_S, ESTADO_X, true),
                _ => (ESTADO_X, ESTADO_S, false),
            };
            m.ld_a_mem(origem);
            m.ld_mem_a(destino);
            if flags {
                atualizar_flags_de_a(m, ctx, 0x82);
            }
            cair_para_seguinte(m);
        }
        Mnemonico::Inx | Mnemonico::Iny | Mnemonico::Dex | Mnemonico::Dey => {
            let estado = if matches!(original.mnemonico, Mnemonico::Inx | Mnemonico::Dex) {
                ESTADO_X
            } else {
                ESTADO_Y
            };
            m.ld_a_mem(estado);
            if matches!(original.mnemonico, Mnemonico::Inx | Mnemonico::Iny) {
                m.inc_r(REG_A);
            } else {
                m.dec_r(REG_A);
            }
            m.ld_mem_a(estado);
            atualizar_flags_de_a(m, ctx, 0x82);
            cair_para_seguinte(m);
        }
        Mnemonico::Inc | Mnemonico::Dec => {
            endereco_efetivo(m, instrucao);
            chamar(m, ctx, "ler_memoria");
            if original.mnemonico == Mnemonico::Inc {
                m.inc_r(REG_A);
            } else {
                m.dec_r(REG_A);
            }
            chamar(m, ctx, "escrever_memoria");
            atualizar_flags_de_a(m, ctx, 0x82);
            cair_para_seguinte(m);
        }
        Mnemonico::Adc | Mnemonico::Sbc => {
            carregar_valor(m, ctx, instrucao);
            m.ld_mem_a(TEMP0); // operando
            m.ld_a_mem(ESTADO_A);
            m.ld_mem_a(TEMP2); // A antigo (overflow)
            // Carry de entrada: ADC usa C; SBC usa ~C no SM83.
            m.ld_a_mem(ESTADO_P);
            m.rrca();
            if original.mnemonico == Mnemonico::Sbc {
                m.ccf();
            }
            m.ld_a_mem(ESTADO_A);
            m.ld_hl_imm(TEMP0);
            if original.mnemonico == Mnemonico::Adc {
                m.adc_a_r(REG_HL);
            } else {
                m.sbc_a_r(REG_HL);
            }
            m.ld_mem_a(ESTADO_A);
            m.ld_mem_a(TEMP1); // resultado
            m.push_af();
            m.pop_bc();
            if original.mnemonico == Mnemonico::Sbc {
                // Carry do SM83 e emprestimo; o do 6502 e o inverso.
                m.ld_r_r(REG_A, REG_C);
                m.xor_imm(0x10);
                m.ld_r_r(REG_C, REG_A);
            }
            // Overflow: ADC ((antigo^res)&(operando^res)) / SBC
            // ((antigo^res)&(antigo^operando)), bit7.
            m.ld_a_mem(TEMP2);
            m.ld_hl_imm(TEMP1);
            m.xor_r(REG_HL);
            m.ld_r_r(REG_D, REG_A);
            if original.mnemonico == Mnemonico::Adc {
                m.ld_a_mem(TEMP0);
                m.ld_hl_imm(TEMP1);
                m.xor_r(REG_HL);
            } else {
                m.ld_a_mem(TEMP2);
                m.ld_hl_imm(TEMP0);
                m.xor_r(REG_HL);
            }
            m.and_r(REG_D);
            m.and_imm(0x80);
            let sem_overflow = m.rotulo_local("sem_overflow");
            let fim_overflow = m.rotulo_local("fim_overflow");
            m.jr_cond_rotulo(COND_Z, &sem_overflow);
            m.ld_r_imm(REG_D, 0x40);
            m.jr_rotulo(&fim_overflow);
            m.rotulo(&sem_overflow);
            m.ld_r_imm(REG_D, 0);
            m.rotulo(&fim_overflow);
            m.ld_r_imm(REG_E, 0xc3); // N V Z C
            chamar(m, ctx, "atualizar_p");
            cair_para_seguinte(m);
        }
        Mnemonico::And | Mnemonico::Ora | Mnemonico::Eor => {
            carregar_valor(m, ctx, instrucao);
            m.ld_mem_a(TEMP0);
            m.ld_a_mem(ESTADO_A);
            m.ld_hl_imm(TEMP0);
            match original.mnemonico {
                Mnemonico::And => m.and_r(REG_HL),
                Mnemonico::Ora => m.or_r(REG_HL),
                _ => m.xor_r(REG_HL),
            }
            m.ld_mem_a(ESTADO_A);
            atualizar_flags_de_a(m, ctx, 0x82);
            cair_para_seguinte(m);
        }
        Mnemonico::Cmp | Mnemonico::Cpx | Mnemonico::Cpy => {
            carregar_valor(m, ctx, instrucao);
            m.ld_mem_a(TEMP0);
            let estado = match original.mnemonico {
                Mnemonico::Cmp => ESTADO_A,
                Mnemonico::Cpx => ESTADO_X,
                _ => ESTADO_Y,
            };
            m.ld_a_mem(estado);
            m.ld_hl_imm(TEMP0);
            m.sub_r(REG_HL); // carry SM83 = emprestimo; 6502 e o inverso
            m.push_af();
            m.pop_bc();
            m.ld_r_r(REG_A, REG_C);
            m.xor_imm(0x10);
            m.ld_r_r(REG_C, REG_A);
            m.ld_r_imm(REG_D, 0);
            m.ld_r_imm(REG_E, 0x83); // N Z C
            chamar(m, ctx, "atualizar_p");
            cair_para_seguinte(m);
        }
        Mnemonico::Bit => {
            carregar_valor(m, ctx, instrucao);
            m.ld_mem_a(TEMP0);
            m.ld_a_mem(ESTADO_A);
            m.ld_hl_imm(TEMP0);
            m.and_r(REG_HL);
            m.push_af();
            m.pop_bc();
            m.ld_a_mem(TEMP0);
            m.and_imm(0xc0); // N e V vem do operando
            m.ld_r_r(REG_D, REG_A);
            m.ld_r_imm(REG_E, 0xc2); // N V Z
            chamar(m, ctx, "atualizar_p");
            cair_para_seguinte(m);
        }
        Mnemonico::Asl | Mnemonico::Lsr | Mnemonico::Rol | Mnemonico::Ror => {
            let acumulador = original.modo == ModoEndereco::Acumulador;
            if acumulador {
                m.ld_a_mem(ESTADO_A);
            } else {
                endereco_efetivo(m, instrucao);
                chamar(m, ctx, "ler_memoria");
            }
            // ROL/ROR precisam do carry de entrada no SM83.
            if matches!(original.mnemonico, Mnemonico::Rol | Mnemonico::Ror) {
                m.ld_r_r(REG_B, REG_A);
                m.ld_a_mem(ESTADO_P);
                m.rrca();
                m.ld_r_r(REG_A, REG_B);
            }
            match original.mnemonico {
                Mnemonico::Asl => m.sla_r(REG_A),
                Mnemonico::Lsr => m.srl_r(REG_A),
                Mnemonico::Rol => m.rl_r(REG_A),
                _ => m.rr_r(REG_A),
            }
            if acumulador {
                m.ld_mem_a(ESTADO_A);
            } else {
                chamar(m, ctx, "escrever_memoria");
            }
            m.push_af();
            m.pop_bc();
            m.ld_r_imm(REG_D, 0);
            m.ld_r_imm(REG_E, 0x83); // N Z C
            chamar(m, ctx, "atualizar_p");
            cair_para_seguinte(m);
        }
        Mnemonico::Pha => {
            m.ld_a_mem(ESTADO_A);
            chamar(m, ctx, "empilhar_a");
            cair_para_seguinte(m);
        }
        Mnemonico::Php => {
            m.ld_a_mem(ESTADO_P);
            m.or_imm(0x30);
            chamar(m, ctx, "empilhar_a");
            cair_para_seguinte(m);
        }
        Mnemonico::Pla => {
            chamar(m, ctx, "desempilhar_a");
            m.ld_mem_a(ESTADO_A);
            atualizar_flags_de_a(m, ctx, 0x82);
            cair_para_seguinte(m);
        }
        Mnemonico::Plp => {
            chamar(m, ctx, "desempilhar_a");
            m.and_imm(0xef);
            m.or_imm(0x20);
            m.ld_mem_a(ESTADO_P);
            cair_para_seguinte(m);
        }
        Mnemonico::Clc => { definir_flag(m, 0x01, false); cair_para_seguinte(m); }
        Mnemonico::Sec => { definir_flag(m, 0x01, true); cair_para_seguinte(m); }
        Mnemonico::Cli => { definir_flag(m, 0x04, false); cair_para_seguinte(m); }
        Mnemonico::Sei => { definir_flag(m, 0x04, true); cair_para_seguinte(m); }
        Mnemonico::Cld => { definir_flag(m, 0x08, false); cair_para_seguinte(m); }
        Mnemonico::Sed => { definir_flag(m, 0x08, true); cair_para_seguinte(m); }
        Mnemonico::Clv => { definir_flag(m, 0x40, false); cair_para_seguinte(m); }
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
            m.ld_a_mem(ESTADO_P);
            m.bit_r(bit, REG_A);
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
            m.ld_r_imm(REG_A, (retorno_menos_um >> 8) as u8);
            chamar(m, ctx, "empilhar_a");
            m.ld_r_imm(REG_A, retorno_menos_um as u8);
            chamar(m, ctx, "empilhar_a");
            saltar_para(m, ctx, local, original.operando);
        }
        Mnemonico::Rts => {
            chamar(m, ctx, "desempilhar_a");
            m.ld_mem_a(TEMP0);
            chamar(m, ctx, "desempilhar_a");
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP0);
            m.ld_r_r(REG_L, REG_A);
            m.inc_hl();
            m.jp(ctx.rotina("despachar"));
        }
        Mnemonico::Rti => {
            chamar(m, ctx, "desempilhar_a");
            m.and_imm(0xef);
            m.or_imm(0x20);
            m.ld_mem_a(ESTADO_P);
            chamar(m, ctx, "desempilhar_a");
            m.ld_mem_a(TEMP0);
            chamar(m, ctx, "desempilhar_a");
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP0);
            m.ld_r_r(REG_L, REG_A);
            m.jp(ctx.rotina("despachar"));
        }
        Mnemonico::Brk => {
            let retorno = local.endereco.wrapping_add(2);
            m.ld_r_imm(REG_A, (retorno >> 8) as u8);
            chamar(m, ctx, "empilhar_a");
            m.ld_r_imm(REG_A, retorno as u8);
            chamar(m, ctx, "empilhar_a");
            m.ld_a_mem(ESTADO_P);
            m.or_imm(0x30);
            chamar(m, ctx, "empilhar_a");
            definir_flag(m, 0x04, true);
            m.ld_hl_imm(ctx.vetor_irq);
            m.jp(ctx.rotina("despachar"));
        }
        outro => panic!("mnemonico nao traduzido: {outro:?}"),
    }
}
