// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Representacao intermediaria (marco M2), liveness de flags e
//! interpretador de referencia do 6502.
//!
//! Nesta fase a IR fica perto da instrucao original: cada `InstrucaoIr`
//! carrega a instrucao 6502, a regiao de memoria do operando quando ela e
//! conhecida na traducao, e os conjuntos de flags que a instrucao define,
//! usa e que continuam vivas na saida. E isso que permite ao backend SM83
//! nao materializar flag morta (por exemplo, o N de um `LDA` seguido de
//! outro `LDA`).
//!
//! O interpretador (`executar`) e o modelo de referencia da secao 9 do
//! documento de arquitetura: ele executa uma instrucao 6502 completa, com
//! flags exatas, para os testes diferenciais compararem contra o codigo
//! SM83 gerado. Modo decimal nao existe no 2A03 do NES e e ignorado.

use std::collections::BTreeMap;

use descobrir::{Descoberta, Local};
use mos6502::{Instrucao, Mnemonico, ModoEndereco};

/// Conjunto de flags do 6502, nos bits do registrador de status (P).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Flags(pub u8);

impl Flags {
    pub const C: Flags = Flags(0x01);
    pub const Z: Flags = Flags(0x02);
    pub const I: Flags = Flags(0x04);
    pub const D: Flags = Flags(0x08);
    pub const B: Flags = Flags(0x10);
    pub const U: Flags = Flags(0x20);
    pub const V: Flags = Flags(0x40);
    pub const N: Flags = Flags(0x80);

    pub const NENHUMA: Flags = Flags(0);
    pub const TODAS: Flags = Flags(0xff);

    pub fn contem(self, outra: Flags) -> bool {
        self.0 & outra.0 == outra.0
    }

    pub fn uniao(self, outra: Flags) -> Flags {
        Flags(self.0 | outra.0)
    }

    pub fn intersecao(self, outra: Flags) -> Flags {
        Flags(self.0 & outra.0)
    }

    pub fn diferenca(self, outra: Flags) -> Flags {
        Flags(self.0 & !outra.0)
    }
}

/// Regiao do mapa de memoria do NES a que um endereco pertence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Regiao {
    PaginaZero,
    Pilha,
    Ram,
    /// Registrador da PPU, ja reduzido pelo espelho: 0..=7 ($2000-$2007).
    Ppu(u8),
    /// Registrador de APU/IO: $4000-$401F viram 0x00..=0x1F. A faixa de
    /// expansao $4020-$5FFF (cartucho/mapper) tambem cai aqui, com o valor
    /// sentinela 0x20, para o backend tratar como acesso generico ao
    /// barramento em vez de fingir que e ROM ou SRAM.
    ApuIo(u8),
    Rom,
    Sram,
}

pub fn classificar_regiao(endereco: u16) -> Regiao {
    match endereco {
        0x0000..=0x00ff => Regiao::PaginaZero,
        0x0100..=0x01ff => Regiao::Pilha,
        // RAM interna de 2 KiB e seus espelhos ate $1FFF.
        0x0200..=0x1fff => Regiao::Ram,
        0x2000..=0x3fff => Regiao::Ppu((endereco & 0x0007) as u8),
        0x4000..=0x401f => Regiao::ApuIo((endereco - 0x4000) as u8),
        0x4020..=0x5fff => Regiao::ApuIo(0x20),
        0x6000..=0x7fff => Regiao::Sram,
        0x8000..=0xffff => Regiao::Rom,
    }
}

/// Uma instrucao 6502 baixada para a IR, com flags explicitas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstrucaoIr {
    pub local: Local,
    pub original: Instrucao,
    /// Regiao do operando quando o endereco (ou a base, nos indexados) e
    /// conhecido na traducao; `None` para imediato, indiretos, relativo e
    /// modos sem operando de memoria.
    pub regiao: Option<Regiao>,
    /// Flags que a instrucao escreve.
    pub define: Flags,
    /// Flags que a instrucao le (antes de escrever as que define).
    pub usa: Flags,
    /// Flags vivas na saida, pela analise de liveness de `baixar`: uma
    /// flag definida aqui e ausente deste conjunto esta morta e o backend
    /// nao precisa materializa-la.
    pub vivas_saida: Flags,
}

/// Flags (define, usa) de cada mnemonico. B e U nunca sao definidos por
/// instrucao comum: B so existe na copia empilhada por PHP/BRK, e U e
/// sempre 1. PLP/RTI restauram todas menos B e U.
fn flags_do_mnemonico(mnemonico: Mnemonico) -> (Flags, Flags) {
    use Mnemonico::*;
    let nz = Flags::N.uniao(Flags::Z);
    let nzc = nz.uniao(Flags::C);
    let nvzc = nzc.uniao(Flags::V);
    let restauradas = Flags::TODAS.diferenca(Flags::B.uniao(Flags::U));
    match mnemonico {
        Adc | Sbc => (nvzc, Flags::C),
        And | Ora | Eor | Lda | Ldx | Ldy => (nz, Flags::NENHUMA),
        Asl | Lsr => (nzc, Flags::NENHUMA),
        Rol | Ror => (nzc, Flags::C),
        Bit => (Flags::N.uniao(Flags::V).uniao(Flags::Z), Flags::NENHUMA),
        Bcc | Bcs => (Flags::NENHUMA, Flags::C),
        Beq | Bne => (Flags::NENHUMA, Flags::Z),
        Bmi | Bpl => (Flags::NENHUMA, Flags::N),
        Bvc | Bvs => (Flags::NENHUMA, Flags::V),
        // BRK empilha o status inteiro e liga I.
        Brk => (Flags::I, Flags::TODAS),
        Clc | Sec => (Flags::C, Flags::NENHUMA),
        Cld | Sed => (Flags::D, Flags::NENHUMA),
        Cli | Sei => (Flags::I, Flags::NENHUMA),
        Clv => (Flags::V, Flags::NENHUMA),
        Cmp | Cpx | Cpy => (nzc, Flags::NENHUMA),
        Dec | Inc | Dex | Dey | Inx | Iny => (nz, Flags::NENHUMA),
        Jmp | Jsr | Rts | Nop => (Flags::NENHUMA, Flags::NENHUMA),
        Pha | Sta | Stx | Sty | Txs => (Flags::NENHUMA, Flags::NENHUMA),
        Php => (Flags::NENHUMA, Flags::TODAS),
        Pla | Tax | Tay | Tsx | Txa | Tya => (nz, Flags::NENHUMA),
        Plp | Rti => (restauradas, Flags::NENHUMA),
    }
}

fn regiao_do_operando(instrucao: &Instrucao) -> Option<Regiao> {
    match instrucao.modo {
        ModoEndereco::PaginaZero
        | ModoEndereco::PaginaZeroX
        | ModoEndereco::PaginaZeroY
        | ModoEndereco::Absoluto
        | ModoEndereco::AbsolutoX
        | ModoEndereco::AbsolutoY => Some(classificar_regiao(instrucao.operando)),
        _ => None,
    }
}

/// Baixa todas as instrucoes descobertas para a IR, ordenadas por local, e
/// roda a analise de liveness de flags preenchendo `vivas_saida`.
///
/// A analise e backward sobre os sucessores reais de cada instrucao
/// (sequencia, desvio tomado/nao tomado, alvo de JSR mais a continuacao).
/// RTS/RTI/BRK e o salto indireto nao tem sucessor conhecido localmente:
/// neles, `vivas_saida` e `Flags::TODAS` de forma conservadora, porque o
/// chamador (ou o destino desconhecido) pode usar qualquer flag deixada
/// aqui — por exemplo, carry como valor de retorno de uma funcao.
pub fn baixar(descoberta: &Descoberta) -> Vec<InstrucaoIr> {
    let mut instrucoes: Vec<InstrucaoIr> = descoberta
        .instrucoes
        .iter()
        .map(|(local, original)| {
            let (define, usa) = flags_do_mnemonico(original.mnemonico);
            InstrucaoIr {
                local: *local,
                original: *original,
                regiao: regiao_do_operando(original),
                define,
                usa,
                vivas_saida: Flags::NENHUMA,
            }
        })
        .collect();

    let indice: BTreeMap<Local, usize> = instrucoes
        .iter()
        .enumerate()
        .map(|(i, instrucao)| (instrucao.local, i))
        .collect();

    // Ponto fixo iterativo: vivas_saida(i) = uniao das vivas_entrada dos
    // sucessores, onde vivas_entrada(j) = usa(j) U (vivas_saida(j) - define(j)).
    loop {
        let mut mudou = false;
        for i in (0..instrucoes.len()).rev() {
            let nova = match sucessores(&instrucoes[i], &indice) {
                Sucessores::Conservador => Flags::TODAS,
                Sucessores::Lista(lista) => {
                    let mut uniao = Flags::NENHUMA;
                    for j in lista {
                        let sucessor = &instrucoes[j];
                        let entrada = sucessor
                            .usa
                            .uniao(sucessor.vivas_saida.diferenca(sucessor.define));
                        uniao = uniao.uniao(entrada);
                    }
                    uniao
                }
            };
            if nova != instrucoes[i].vivas_saida {
                instrucoes[i].vivas_saida = nova;
                mudou = true;
            }
        }
        if !mudou {
            break;
        }
    }
    instrucoes
}

enum Sucessores {
    Lista(Vec<usize>),
    /// Sem sucessor conhecido: qualquer flag pode ser usada depois.
    Conservador,
}

fn sucessores(instrucao: &InstrucaoIr, indice: &BTreeMap<Local, usize>) -> Sucessores {
    let original = &instrucao.original;
    let seguinte = instrucao
        .local
        .endereco
        .wrapping_add(original.tamanho as u16);
    let enderecos: Vec<u16> = match original.mnemonico {
        Mnemonico::Rts | Mnemonico::Rti | Mnemonico::Brk => return Sucessores::Conservador,
        Mnemonico::Jmp => {
            if original.modo == ModoEndereco::Indireto {
                return Sucessores::Conservador;
            }
            vec![original.operando]
        }
        Mnemonico::Jsr => vec![original.operando, seguinte],
        mnemonico if mnemonico.eh_desvio_condicional() => {
            match original.destino_desvio(instrucao.local.endereco) {
                Some(destino) => vec![destino, seguinte],
                None => return Sucessores::Conservador,
            }
        }
        _ => vec![seguinte],
    };

    let mut lista = Vec::new();
    for endereco in enderecos {
        match buscar_local(indice, instrucao.local, endereco) {
            Some(local) => lista.push(indice[&local]),
            // Sucessor fora do codigo descoberto (RAM, dado, caminho nao
            // seguido): nao sabemos quem consome as flags ali.
            None => return Sucessores::Conservador,
        }
    }
    Sucessores::Lista(lista)
}

/// Acha o local descoberto para um endereco da CPU. No NROM, $8000-$BFFF e
/// o banco 0 e $C000-$FFFF o banco 1 (no de 16 KiB, tudo canonizado para a
/// janela alta no banco 0); tentamos essas formas antes de qualquer outro
/// banco com o mesmo endereco.
fn buscar_local(
    indice: &BTreeMap<Local, usize>,
    origem: Local,
    endereco: u16,
) -> Option<Local> {
    let candidatos = [
        Local {
            banco: if endereco >= 0xc000 { 1 } else { 0 },
            endereco,
        },
        Local {
            banco: origem.banco,
            endereco,
        },
        Local {
            banco: 0,
            endereco: endereco | 0x4000,
        },
    ];
    for candidato in candidatos {
        if indice.contains_key(&candidato) {
            return Some(candidato);
        }
    }
    indice
        .keys()
        .find(|local| local.endereco == endereco)
        .copied()
}

/// Estado da CPU 6502 para o interpretador de referencia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estado {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
}

impl Estado {
    /// Estado pos-RESET: pilha em $FD (o reset decrementa S tres vezes a
    /// partir de $00 sem empilhar) e P com U e I ligados.
    pub fn novo(pc: u16) -> Estado {
        Estado {
            a: 0,
            x: 0,
            y: 0,
            s: 0xfd,
            p: 0x24,
            pc,
        }
    }
}

/// Barramento de memoria visto pelo interpretador. Quem chama decide o que
/// cada endereco significa (RAM, PPU, ROM...); aqui e so ler/escrever byte.
pub trait Memoria {
    fn ler(&mut self, endereco: u16) -> u8;
    fn escrever(&mut self, endereco: u16, valor: u8);
}

/// O que a instrucao executada fez com o fluxo de controle. O `pc` do
/// estado ja esta atualizado quando `executar` retorna.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fluxo {
    Seguinte,
    Salto,
    Chamada,
    Retorno,
    RetornoInterrupcao,
}

fn definir_flag(estado: &mut Estado, flag: Flags, ligada: bool) {
    if ligada {
        estado.p |= flag.0;
    } else {
        estado.p &= !flag.0;
    }
}

fn definir_nz(estado: &mut Estado, valor: u8) {
    definir_flag(estado, Flags::N, valor & 0x80 != 0);
    definir_flag(estado, Flags::Z, valor == 0);
}

fn empilhar(estado: &mut Estado, memoria: &mut dyn Memoria, valor: u8) {
    memoria.escrever(0x0100 | estado.s as u16, valor);
    estado.s = estado.s.wrapping_sub(1);
}

fn desempilhar(estado: &mut Estado, memoria: &mut dyn Memoria) -> u8 {
    estado.s = estado.s.wrapping_add(1);
    memoria.ler(0x0100 | estado.s as u16)
}

fn ler_u16(memoria: &mut dyn Memoria, endereco: u16) -> u16 {
    let baixo = memoria.ler(endereco) as u16;
    let alto = memoria.ler(endereco.wrapping_add(1)) as u16;
    baixo | (alto << 8)
}

/// Endereco efetivo dos modos com operando de memoria. Os modos de pagina
/// zero e os indiretos fazem wrap dentro da pagina zero, como o hardware.
fn endereco_efetivo(
    instrucao: &Instrucao,
    estado: &Estado,
    memoria: &mut dyn Memoria,
) -> Option<u16> {
    let operando = instrucao.operando;
    match instrucao.modo {
        ModoEndereco::PaginaZero => Some(operando & 0x00ff),
        ModoEndereco::PaginaZeroX => {
            Some((operando as u8).wrapping_add(estado.x) as u16)
        }
        ModoEndereco::PaginaZeroY => {
            Some((operando as u8).wrapping_add(estado.y) as u16)
        }
        ModoEndereco::Absoluto => Some(operando),
        ModoEndereco::AbsolutoX => Some(operando.wrapping_add(estado.x as u16)),
        ModoEndereco::AbsolutoY => Some(operando.wrapping_add(estado.y as u16)),
        ModoEndereco::IndiretoX => {
            let ponteiro = (operando as u8).wrapping_add(estado.x);
            let baixo = memoria.ler(ponteiro as u16) as u16;
            let alto = memoria.ler(ponteiro.wrapping_add(1) as u16) as u16;
            Some(baixo | (alto << 8))
        }
        ModoEndereco::IndiretoY => {
            let ponteiro = operando as u8;
            let baixo = memoria.ler(ponteiro as u16) as u16;
            let alto = memoria.ler(ponteiro.wrapping_add(1) as u16) as u16;
            Some((baixo | (alto << 8)).wrapping_add(estado.y as u16))
        }
        ModoEndereco::Indireto => {
            // Bug de pagina do 6502: em JMP ($10FF), o byte alto vem de
            // $1000, nao de $1100.
            let baixo = memoria.ler(operando) as u16;
            let endereco_alto = (operando & 0xff00) | (operando.wrapping_add(1) & 0x00ff);
            let alto = memoria.ler(endereco_alto) as u16;
            Some(baixo | (alto << 8))
        }
        ModoEndereco::Implicito
        | ModoEndereco::Acumulador
        | ModoEndereco::Imediato
        | ModoEndereco::Relativo => None,
    }
}

fn valor_operando(
    instrucao: &Instrucao,
    estado: &Estado,
    memoria: &mut dyn Memoria,
) -> u8 {
    match instrucao.modo {
        ModoEndereco::Imediato => instrucao.operando as u8,
        ModoEndereco::Acumulador => estado.a,
        _ => {
            let endereco = endereco_efetivo(instrucao, estado, memoria)
                .expect("modo com operando de memoria tem endereco efetivo");
            memoria.ler(endereco)
        }
    }
}

fn somar_com_carry(estado: &mut Estado, valor: u8) {
    let carry = (estado.p & Flags::C.0) as u16;
    let soma = estado.a as u16 + valor as u16 + carry;
    let resultado = soma as u8;
    // Overflow: operandos de mesmo sinal gerando resultado de sinal oposto.
    let overflow = !(estado.a ^ valor) & (estado.a ^ resultado) & 0x80 != 0;
    estado.a = resultado;
    definir_flag(estado, Flags::C, soma > 0xff);
    definir_flag(estado, Flags::V, overflow);
    definir_nz(estado, resultado);
}

fn comparar(estado: &mut Estado, registrador: u8, valor: u8) {
    let resultado = registrador.wrapping_sub(valor);
    // No 6502, C ligado significa "nao houve emprestimo": registrador >= valor.
    definir_flag(estado, Flags::C, registrador >= valor);
    definir_nz(estado, resultado);
}

/// Executa uma instrucao 6502 completa sobre `estado` e `memoria`.
/// O `pc` inicial e o de `estado.pc`; ao retornar, ele ja aponta para a
/// proxima instrucao (ou para o destino do salto/chamada/retorno).
pub fn executar(
    instrucao: &InstrucaoIr,
    estado: &mut Estado,
    memoria: &mut dyn Memoria,
) -> Fluxo {
    let original = &instrucao.original;
    let pc = estado.pc;
    let seguinte = pc.wrapping_add(original.tamanho as u16);
    estado.pc = seguinte;

    use Mnemonico::*;
    match original.mnemonico {
        Adc => somar_com_carry(estado, valor_operando(original, estado, memoria)),
        Sbc => {
            // SBC e ADC com o operando invertido; o carry entra como
            // "nao houve emprestimo".
            let valor = valor_operando(original, estado, memoria);
            somar_com_carry(estado, !valor);
        }
        And => {
            estado.a &= valor_operando(original, estado, memoria);
            definir_nz(estado, estado.a);
        }
        Ora => {
            estado.a |= valor_operando(original, estado, memoria);
            definir_nz(estado, estado.a);
        }
        Eor => {
            estado.a ^= valor_operando(original, estado, memoria);
            definir_nz(estado, estado.a);
        }
        Lda => {
            estado.a = valor_operando(original, estado, memoria);
            definir_nz(estado, estado.a);
        }
        Ldx => {
            estado.x = valor_operando(original, estado, memoria);
            definir_nz(estado, estado.x);
        }
        Ldy => {
            estado.y = valor_operando(original, estado, memoria);
            definir_nz(estado, estado.y);
        }
        Sta | Stx | Sty => {
            let valor = match original.mnemonico {
                Sta => estado.a,
                Stx => estado.x,
                _ => estado.y,
            };
            let endereco = endereco_efetivo(original, estado, memoria)
                .expect("store tem endereco efetivo");
            memoria.escrever(endereco, valor);
        }
        Cmp => comparar(estado, estado.a, valor_operando(original, estado, memoria)),
        Cpx => comparar(estado, estado.x, valor_operando(original, estado, memoria)),
        Cpy => comparar(estado, estado.y, valor_operando(original, estado, memoria)),
        Bit => {
            let valor = valor_operando(original, estado, memoria);
            definir_flag(estado, Flags::Z, estado.a & valor == 0);
            definir_flag(estado, Flags::N, valor & 0x80 != 0);
            definir_flag(estado, Flags::V, valor & 0x40 != 0);
        }
        Asl | Lsr | Rol | Ror => {
            let valor = valor_operando(original, estado, memoria);
            let carry_antigo = estado.p & Flags::C.0 != 0;
            let (resultado, carry) = match original.mnemonico {
                Asl => (valor << 1, valor & 0x80 != 0),
                Lsr => (valor >> 1, valor & 0x01 != 0),
                Rol => ((valor << 1) | carry_antigo as u8, valor & 0x80 != 0),
                _ => ((valor >> 1) | ((carry_antigo as u8) << 7), valor & 0x01 != 0),
            };
            definir_flag(estado, Flags::C, carry);
            definir_nz(estado, resultado);
            if original.modo == ModoEndereco::Acumulador {
                estado.a = resultado;
            } else {
                let endereco = endereco_efetivo(original, estado, memoria)
                    .expect("shift de memoria tem endereco efetivo");
                memoria.escrever(endereco, resultado);
            }
        }
        Inc | Dec => {
            let endereco = endereco_efetivo(original, estado, memoria)
                .expect("inc/dec tem endereco efetivo");
            let valor = memoria.ler(endereco);
            let resultado = if original.mnemonico == Inc {
                valor.wrapping_add(1)
            } else {
                valor.wrapping_sub(1)
            };
            memoria.escrever(endereco, resultado);
            definir_nz(estado, resultado);
        }
        Inx => {
            estado.x = estado.x.wrapping_add(1);
            definir_nz(estado, estado.x);
        }
        Iny => {
            estado.y = estado.y.wrapping_add(1);
            definir_nz(estado, estado.y);
        }
        Dex => {
            estado.x = estado.x.wrapping_sub(1);
            definir_nz(estado, estado.x);
        }
        Dey => {
            estado.y = estado.y.wrapping_sub(1);
            definir_nz(estado, estado.y);
        }
        Tax => {
            estado.x = estado.a;
            definir_nz(estado, estado.x);
        }
        Tay => {
            estado.y = estado.a;
            definir_nz(estado, estado.y);
        }
        Txa => {
            estado.a = estado.x;
            definir_nz(estado, estado.a);
        }
        Tya => {
            estado.a = estado.y;
            definir_nz(estado, estado.a);
        }
        Tsx => {
            estado.x = estado.s;
            definir_nz(estado, estado.x);
        }
        Txs => estado.s = estado.x,
        Pha => empilhar(estado, memoria, estado.a),
        Php => {
            // Na copia empilhada, B e U vao ligados.
            let valor = estado.p | 0x30;
            empilhar(estado, memoria, valor);
        }
        Pla => {
            estado.a = desempilhar(estado, memoria);
            definir_nz(estado, estado.a);
        }
        Plp => {
            let valor = desempilhar(estado, memoria);
            estado.p = (valor & !0x10) | 0x20;
        }
        Clc => definir_flag(estado, Flags::C, false),
        Sec => definir_flag(estado, Flags::C, true),
        Cli => definir_flag(estado, Flags::I, false),
        Sei => definir_flag(estado, Flags::I, true),
        Cld => definir_flag(estado, Flags::D, false),
        Sed => definir_flag(estado, Flags::D, true),
        Clv => definir_flag(estado, Flags::V, false),
        Nop => {}
        Bcc | Bcs | Beq | Bne | Bmi | Bpl | Bvc | Bvs => {
            let (flag, esperado) = match original.mnemonico {
                Bcc => (Flags::C, false),
                Bcs => (Flags::C, true),
                Beq => (Flags::Z, true),
                Bne => (Flags::Z, false),
                Bmi => (Flags::N, true),
                Bpl => (Flags::N, false),
                Bvc => (Flags::V, false),
                _ => (Flags::V, true),
            };
            if (estado.p & flag.0 != 0) == esperado {
                if let Some(destino) = original.destino_desvio(pc) {
                    estado.pc = destino;
                    return Fluxo::Salto;
                }
            }
        }
        Jmp => {
            estado.pc = if original.modo == ModoEndereco::Indireto {
                endereco_efetivo(original, estado, memoria)
                    .expect("jmp indireto tem endereco efetivo")
            } else {
                original.operando
            };
            return Fluxo::Salto;
        }
        Jsr => {
            // Empilha o endereco do ultimo byte da instrucao (retorno - 1).
            let retorno = seguinte.wrapping_sub(1);
            empilhar(estado, memoria, (retorno >> 8) as u8);
            empilhar(estado, memoria, retorno as u8);
            estado.pc = original.operando;
            return Fluxo::Chamada;
        }
        Rts => {
            let baixo = desempilhar(estado, memoria) as u16;
            let alto = desempilhar(estado, memoria) as u16;
            estado.pc = (baixo | (alto << 8)).wrapping_add(1);
            return Fluxo::Retorno;
        }
        Brk => {
            // Empilha pc+2 (pula o byte de assinatura) e o status com B/U.
            let retorno = pc.wrapping_add(2);
            empilhar(estado, memoria, (retorno >> 8) as u8);
            empilhar(estado, memoria, retorno as u8);
            let valor = estado.p | 0x30;
            empilhar(estado, memoria, valor);
            definir_flag(estado, Flags::I, true);
            estado.pc = ler_u16(memoria, 0xfffe);
            return Fluxo::Salto;
        }
        Rti => {
            let valor = desempilhar(estado, memoria);
            estado.p = (valor & !0x10) | 0x20;
            let baixo = desempilhar(estado, memoria) as u16;
            let alto = desempilhar(estado, memoria) as u16;
            estado.pc = baixo | (alto << 8);
            return Fluxo::RetornoInterrupcao;
        }
    }
    Fluxo::Seguinte
}

#[cfg(test)]
mod testes {
    use super::*;

    struct MemoriaSimples {
        dados: Box<[u8; 65536]>,
    }

    impl MemoriaSimples {
        fn nova() -> MemoriaSimples {
            MemoriaSimples {
                dados: Box::new([0; 65536]),
            }
        }
    }

    impl Memoria for MemoriaSimples {
        fn ler(&mut self, endereco: u16) -> u8 {
            self.dados[endereco as usize]
        }

        fn escrever(&mut self, endereco: u16, valor: u8) {
            self.dados[endereco as usize] = valor;
        }
    }

    fn ir_de(bytes: &[u8], endereco: u16) -> InstrucaoIr {
        let original = mos6502::decodificar(bytes).unwrap();
        let (define, usa) = flags_do_mnemonico(original.mnemonico);
        InstrucaoIr {
            local: Local {
                banco: 1,
                endereco,
            },
            original,
            regiao: regiao_do_operando(&original),
            define,
            usa,
            vivas_saida: Flags::NENHUMA,
        }
    }

    fn flag(estado: &Estado, flag: Flags) -> bool {
        estado.p & flag.0 != 0
    }

    // Formulas independentes, escritas com aritmetica de inteiros com
    // sinal, para nao repetir a mesma conta da implementacao.
    fn esperado_adc(a: u8, m: u8, carry: u8) -> (u8, bool, bool, bool, bool) {
        let soma = a as i32 + m as i32 + carry as i32;
        let resultado = soma as u8;
        let soma_sinal = a as i8 as i32 + m as i8 as i32 + carry as i32;
        (
            resultado,
            resultado & 0x80 != 0,
            !(-128..=127).contains(&soma_sinal),
            resultado == 0,
            soma > 0xff,
        )
    }

    fn esperado_sbc(a: u8, m: u8, carry: u8) -> (u8, bool, bool, bool, bool) {
        let diferenca = a as i32 - m as i32 - (1 - carry as i32);
        let resultado = diferenca as u8;
        let diferenca_sinal = a as i8 as i32 - m as i8 as i32 - (1 - carry as i32);
        (
            resultado,
            resultado & 0x80 != 0,
            !(-128..=127).contains(&diferenca_sinal),
            resultado == 0,
            diferenca >= 0,
        )
    }

    #[test]
    fn adc_exaustivo() {
        let instrucao = ir_de(&[0x65, 0x10], 0xc000); // ADC $10
        let mut memoria = MemoriaSimples::nova();
        for a in 0..=255u8 {
            for m in 0..=255u8 {
                for carry in 0..=1u8 {
                    memoria.dados[0x10] = m;
                    let mut estado = Estado::novo(0xc000);
                    estado.a = a;
                    definir_flag(&mut estado, Flags::C, carry == 1);
                    executar(&instrucao, &mut estado, &mut memoria);
                    let (resultado, n, v, z, c) = esperado_adc(a, m, carry);
                    assert_eq!(
                        (estado.a, flag(&estado, Flags::N), flag(&estado, Flags::V),
                         flag(&estado, Flags::Z), flag(&estado, Flags::C)),
                        (resultado, n, v, z, c),
                        "ADC a={a:#04x} m={m:#04x} carry={carry}"
                    );
                }
            }
        }
    }

    #[test]
    fn sbc_exaustivo() {
        let instrucao = ir_de(&[0xe5, 0x10], 0xc000); // SBC $10
        let mut memoria = MemoriaSimples::nova();
        for a in 0..=255u8 {
            for m in 0..=255u8 {
                for carry in 0..=1u8 {
                    memoria.dados[0x10] = m;
                    let mut estado = Estado::novo(0xc000);
                    estado.a = a;
                    definir_flag(&mut estado, Flags::C, carry == 1);
                    executar(&instrucao, &mut estado, &mut memoria);
                    let (resultado, n, v, z, c) = esperado_sbc(a, m, carry);
                    assert_eq!(
                        (estado.a, flag(&estado, Flags::N), flag(&estado, Flags::V),
                         flag(&estado, Flags::Z), flag(&estado, Flags::C)),
                        (resultado, n, v, z, c),
                        "SBC a={a:#04x} m={m:#04x} carry={carry}"
                    );
                }
            }
        }
    }

    #[test]
    fn cmp_exaustivo() {
        let instrucao = ir_de(&[0xc5, 0x10], 0xc000); // CMP $10
        let mut memoria = MemoriaSimples::nova();
        for a in 0..=255u8 {
            for m in 0..=255u8 {
                for carry in 0..=1u8 {
                    memoria.dados[0x10] = m;
                    let mut estado = Estado::novo(0xc000);
                    estado.a = a;
                    definir_flag(&mut estado, Flags::C, carry == 1);
                    executar(&instrucao, &mut estado, &mut memoria);
                    let resultado = (a as i32 - m as i32) as u8;
                    assert_eq!(estado.a, a, "CMP nao muda A");
                    assert_eq!(
                        (flag(&estado, Flags::N), flag(&estado, Flags::Z),
                         flag(&estado, Flags::C)),
                        (resultado & 0x80 != 0, a == m, a >= m),
                        "CMP a={a:#04x} m={m:#04x} carry={carry}"
                    );
                }
            }
        }
    }

    #[test]
    fn bit_copia_bits_7_e_6() {
        let instrucao = ir_de(&[0x24, 0x10], 0xc000); // BIT $10
        let mut memoria = MemoriaSimples::nova();
        memoria.dados[0x10] = 0xc0;
        let mut estado = Estado::novo(0xc000);
        estado.a = 0x01;
        executar(&instrucao, &mut estado, &mut memoria);
        assert!(flag(&estado, Flags::N));
        assert!(flag(&estado, Flags::V));
        assert!(flag(&estado, Flags::Z));

        estado.a = 0x80;
        executar(&instrucao, &mut estado, &mut memoria);
        assert!(!flag(&estado, Flags::Z));
    }

    #[test]
    fn shifts_e_rotacoes() {
        let mut memoria = MemoriaSimples::nova();

        // ASL A: 0x81 -> 0x02, C=1, N=0, Z=0
        let mut estado = Estado::novo(0xc000);
        estado.a = 0x81;
        executar(&ir_de(&[0x0a], 0xc000), &mut estado, &mut memoria);
        assert_eq!(estado.a, 0x02);
        assert!(flag(&estado, Flags::C) && !flag(&estado, Flags::N));

        // LSR A: 0x01 -> 0x00, C=1, Z=1, N=0
        estado.a = 0x01;
        executar(&ir_de(&[0x4a], 0xc000), &mut estado, &mut memoria);
        assert_eq!(estado.a, 0x00);
        assert!(flag(&estado, Flags::C) && flag(&estado, Flags::Z));

        // ROL $10 com C=1: 0x80 -> 0x01, C=1
        memoria.dados[0x10] = 0x80;
        definir_flag(&mut estado, Flags::C, true);
        executar(&ir_de(&[0x26, 0x10], 0xc000), &mut estado, &mut memoria);
        assert_eq!(memoria.dados[0x10], 0x01);
        assert!(flag(&estado, Flags::C));

        // ROR $10 com C=0: 0x01 -> 0x00, C=1, Z=1
        memoria.dados[0x10] = 0x01;
        definir_flag(&mut estado, Flags::C, false);
        executar(&ir_de(&[0x66, 0x10], 0xc000), &mut estado, &mut memoria);
        assert_eq!(memoria.dados[0x10], 0x00);
        assert!(flag(&estado, Flags::C) && flag(&estado, Flags::Z));
    }

    #[test]
    fn modos_indiretos_com_wrap_na_pagina_zero() {
        let mut memoria = MemoriaSimples::nova();
        // Ponteiro em $00/$01 -> $C123; ($FF,X) com X=1 le de $00.
        memoria.dados[0x00] = 0x23;
        memoria.dados[0x01] = 0xc1;
        memoria.dados[0xc123] = 0x77;
        let mut estado = Estado::novo(0xc000);
        estado.x = 1;
        executar(&ir_de(&[0xa1, 0xff], 0xc000), &mut estado, &mut memoria); // LDA ($FF,X)
        assert_eq!(estado.a, 0x77);

        // ($FF),Y: byte baixo em $FF, alto com wrap em $00 -> base $1223.
        memoria.dados[0xff] = 0x23;
        memoria.dados[0x00] = 0x12;
        memoria.dados[0x1225] = 0x55;
        estado.y = 2;
        executar(&ir_de(&[0xb1, 0xff], 0xc000), &mut estado, &mut memoria); // LDA ($FF),Y
        assert_eq!(estado.a, 0x55);

        // $F0,X com X=$20 faz wrap para $10.
        memoria.dados[0x10] = 0x99;
        estado.x = 0x20;
        executar(&ir_de(&[0xb5, 0xf0], 0xc000), &mut estado, &mut memoria); // LDA $F0,X
        assert_eq!(estado.a, 0x99);
    }

    #[test]
    fn jmp_indireto_com_bug_de_pagina() {
        let mut memoria = MemoriaSimples::nova();
        memoria.dados[0x10ff] = 0x34;
        memoria.dados[0x1000] = 0xc0; // alto com bug
        memoria.dados[0x1100] = 0xff; // alto "correto", nao usado
        let mut estado = Estado::novo(0xc000);
        let fluxo = executar(
            &ir_de(&[0x6c, 0xff, 0x10], 0xc000), // JMP ($10FF)
            &mut estado,
            &mut memoria,
        );
        assert_eq!(fluxo, Fluxo::Salto);
        assert_eq!(estado.pc, 0xc034);
    }

    #[test]
    fn pilha_php_plp() {
        let mut memoria = MemoriaSimples::nova();
        let mut estado = Estado::novo(0xc000);
        estado.p = 0x01; // so C; PHP empilha com B e U ligados
        executar(&ir_de(&[0x08], 0xc000), &mut estado, &mut memoria); // PHP
        assert_eq!(memoria.dados[0x01fd], 0x31);
        assert_eq!(estado.s, 0xfc);

        estado.p = 0x24;
        executar(&ir_de(&[0x28], 0xc001), &mut estado, &mut memoria); // PLP
        // B limpo, U ligado, resto restaurado: 0x31 -> 0x21.
        assert_eq!(estado.p, 0x21);
        assert_eq!(estado.s, 0xfd);
    }

    #[test]
    fn jsr_rts_e_brk_rti() {
        let mut memoria = MemoriaSimples::nova();
        memoria.dados[0xfffe] = 0x00;
        memoria.dados[0xffff] = 0xd0;

        let mut estado = Estado::novo(0xc000);
        let fluxo = executar(
            &ir_de(&[0x20, 0x20, 0xc0], 0xc000), // JSR $C020
            &mut estado,
            &mut memoria,
        );
        assert_eq!(fluxo, Fluxo::Chamada);
        assert_eq!(estado.pc, 0xc020);
        assert_eq!(estado.s, 0xfb);
        // Retorno - 1 = $C002 empilhado: alto em $01FD, baixo em $01FC.
        assert_eq!(memoria.dados[0x01fd], 0xc0);
        assert_eq!(memoria.dados[0x01fc], 0x02);

        estado.pc = 0xc020;
        let fluxo = executar(&ir_de(&[0x60], 0xc020), &mut estado, &mut memoria); // RTS
        assert_eq!(fluxo, Fluxo::Retorno);
        assert_eq!(estado.pc, 0xc003);
        assert_eq!(estado.s, 0xfd);

        estado.pc = 0xc010;
        estado.p = 0x20; // U ligado, I limpo
        let fluxo = executar(&ir_de(&[0x00], 0xc010), &mut estado, &mut memoria); // BRK
        assert_eq!(fluxo, Fluxo::Salto);
        assert_eq!(estado.pc, 0xd000);
        assert!(flag(&estado, Flags::I));
        assert_eq!(estado.s, 0xfa);
        assert_eq!(memoria.dados[0x01fd], 0xc0);
        assert_eq!(memoria.dados[0x01fc], 0x12); // pc+2 = $C012
        assert_eq!(memoria.dados[0x01fb], 0x30); // status com B/U

        estado.pc = 0xd000;
        let fluxo = executar(&ir_de(&[0x40], 0xd000), &mut estado, &mut memoria); // RTI
        assert_eq!(fluxo, Fluxo::RetornoInterrupcao);
        assert_eq!(estado.pc, 0xc012);
        assert_eq!(estado.p, 0x20); // B limpo, U ligado, I como estava
        assert_eq!(estado.s, 0xfd);
    }

    #[test]
    fn classificacao_de_regioes() {
        assert_eq!(classificar_regiao(0x0000), Regiao::PaginaZero);
        assert_eq!(classificar_regiao(0x00ff), Regiao::PaginaZero);
        assert_eq!(classificar_regiao(0x0100), Regiao::Pilha);
        assert_eq!(classificar_regiao(0x01ff), Regiao::Pilha);
        assert_eq!(classificar_regiao(0x0200), Regiao::Ram);
        assert_eq!(classificar_regiao(0x1fff), Regiao::Ram);
        assert_eq!(classificar_regiao(0x2000), Regiao::Ppu(0));
        assert_eq!(classificar_regiao(0x2002), Regiao::Ppu(2));
        assert_eq!(classificar_regiao(0x3ff7), Regiao::Ppu(7));
        assert_eq!(classificar_regiao(0x4000), Regiao::ApuIo(0x00));
        assert_eq!(classificar_regiao(0x4016), Regiao::ApuIo(0x16));
        assert_eq!(classificar_regiao(0x401f), Regiao::ApuIo(0x1f));
        assert_eq!(classificar_regiao(0x4020), Regiao::ApuIo(0x20));
        assert_eq!(classificar_regiao(0x5fff), Regiao::ApuIo(0x20));
        assert_eq!(classificar_regiao(0x6000), Regiao::Sram);
        assert_eq!(classificar_regiao(0x7fff), Regiao::Sram);
        assert_eq!(classificar_regiao(0x8000), Regiao::Rom);
        assert_eq!(classificar_regiao(0xffff), Regiao::Rom);
    }

    #[test]
    fn baixar_define_usa_e_regiao() {
        let mut descoberta = Descoberta {
            total_prg: 32 * 1024,
            ..Descoberta::default()
        };
        let programa: [(u16, &[u8]); 4] = [
            (0xc000, &[0x69, 0x01]),       // ADC #$01
            (0xc002, &[0x8d, 0x00, 0x20]), // STA $2000
            (0xc005, &[0xb1, 0x10]),       // LDA ($10),Y
            (0xc007, &[0x60]),             // RTS
        ];
        for (endereco, bytes) in programa {
            descoberta.instrucoes.insert(
                Local {
                    banco: 1,
                    endereco,
                },
                mos6502::decodificar(bytes).unwrap(),
            );
        }
        let ir = baixar(&descoberta);
        assert_eq!(ir.len(), 4);
        assert_eq!(ir[0].define, Flags::N.uniao(Flags::V).uniao(Flags::Z).uniao(Flags::C));
        assert_eq!(ir[0].usa, Flags::C);
        assert_eq!(ir[0].regiao, None); // imediato
        assert_eq!(ir[1].regiao, Some(Regiao::Ppu(0)));
        assert_eq!(ir[1].define, Flags::NENHUMA);
        assert_eq!(ir[2].regiao, None); // indireto: endereco dinamico
        assert_eq!(ir[3].vivas_saida, Flags::TODAS); // RTS conservador
    }

    #[test]
    fn liveness_flag_morta_e_viva() {
        // LDA #$01 / LDA #$02 / BEQ $C006 / RTS
        // O N,Z do primeiro LDA morrem no segundo; o Z do segundo alimenta
        // o BEQ, entao esta vivo na saida dele.
        let mut descoberta = Descoberta {
            total_prg: 32 * 1024,
            ..Descoberta::default()
        };
        let programa: [(u16, &[u8]); 4] = [
            (0xc000, &[0xa9, 0x01]),
            (0xc002, &[0xa9, 0x02]),
            (0xc004, &[0xf0, 0x00]),
            (0xc006, &[0x60]),
        ];
        for (endereco, bytes) in programa {
            descoberta.instrucoes.insert(
                Local {
                    banco: 1,
                    endereco,
                },
                mos6502::decodificar(bytes).unwrap(),
            );
        }
        let ir = baixar(&descoberta);
        assert!(!ir[0].vivas_saida.contem(Flags::Z), "Z do 1o LDA esta morto");
        assert!(!ir[0].vivas_saida.contem(Flags::N), "N do 1o LDA esta morto");
        assert!(ir[1].vivas_saida.contem(Flags::Z), "Z do 2o LDA alimenta o BEQ");
        assert_eq!(ir[2].usa, Flags::Z);
    }

    #[test]
    fn flags_operacoes_de_conjunto() {
        let conjunto = Flags::N.uniao(Flags::Z);
        assert!(conjunto.contem(Flags::Z));
        assert!(!conjunto.contem(Flags::C));
        assert!(conjunto.contem(Flags::NENHUMA));
        assert_eq!(conjunto.intersecao(Flags::Z.uniao(Flags::C)), Flags::Z);
        assert_eq!(conjunto.diferenca(Flags::Z), Flags::N);
        assert_eq!(Flags::TODAS.diferenca(Flags::TODAS), Flags::NENHUMA);
    }
}
