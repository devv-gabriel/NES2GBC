// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Maquina semantica do NES (etapas 1 e 2 do plano em
//! `workspace/proactivity/nes2gbc-maquina-semantica/`).
//!
//! - [`oraculo`]: modelo executavel fiel de CPU 6502 + PPU + APU + mapper 0,
//!   rodando no PC sem limite de tempo real. Produz a verdade de referencia
//!   por quadro (RAM, efeitos, OAM, escritas da APU) e o trace de execucao.
//! - [`ir_semantica`]: a representacao intermediaria explicita em pt-BR
//!   (blocos, operacoes semanticas, efeitos tipados) e o elevador guiado
//!   por descoberta estatica + trace do oraculo.
//! - [`interpretador_ir`]: executa a IR com semantica de CPU propria
//!   (implementacao separada da do oraculo), usando o barramento/dispositivos
//!   do oraculo apenas como modelo de hardware. E isso que torna o teste
//!   diferencial IR x oraculo significativo para CPU/elevacao; o modelo de
//!   dispositivos (PPU/APU) e compartilhado e, portanto, nao e provado pelo
//!   diferencial — ele e validado pelos testes de dispositivo e, quando
//!   disponivel, contra emulador de referencia externo.

pub mod apresentacao;
pub mod interpretador_ir;
pub mod maquina_gbc;
pub mod ir_semantica;
pub mod oraculo;
pub mod roms_sinteticas;

use std::collections::{BTreeMap, BTreeSet};

/// Efeito observavel sobre um dispositivo, na ordem em que aconteceu.
/// E a unidade de comparacao do teste diferencial alem da RAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Efeito {
    /// Escrita num registrador da PPU ($2000-$2007, ja reduzido pelo espelho).
    EscritaPpu { registrador: u8, valor: u8 },
    /// Leitura de registrador da PPU com efeito colateral ($2002/$2004/$2007).
    LeituraPpu { registrador: u8, valor: u8 },
    /// Escrita num registrador da APU/IO ($4000-$4017).
    EscritaApu { registrador: u16, valor: u8 },
    /// Leitura de $4015 (estado da APU).
    LeituraApu { valor: u8 },
    /// DMA de OAM via $4014: pagina da CPU copiada para a OAM.
    TransferirOam { pagina: u8 },
    /// Leitura de joypad ($4016/$4017).
    LerJoypad { porta: u8, valor: u8 },
    /// Escrita no latch do joypad ($4016).
    EscritaJoypad { valor: u8 },
    /// Escrita em registrador de mapper ($8000-$FFFF nos mappers
    /// 1/2/3; valor ja com conflito de barramento aplicado onde a
    /// placa tem conflito — UxROM/CNROM).
    EscritaMapper { endereco: u16, valor: u8 },
}

/// Verdade de referencia de um quadro completo, como o oraculo a produz
/// e como o interpretador da IR deve reproduzi-la.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuadroReferencia {
    pub numero: u64,
    pub ram: Box<[u8; 2048]>,
    pub oam: Box<[u8; 256]>,
    pub paleta: [u8; 32],
    /// Hash FNV-1a da VRAM fisica (nametables) + CHR RAM, se houver.
    pub hash_vram: u64,
    pub efeitos: Vec<Efeito>,
    pub escritas_apu: Vec<(u16, u8)>,
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub p: u8,
    pub ciclos_cpu_no_quadro: u64,
    /// Bancos fisicos de PRG mapeados em $8000/$C000 no fechamento
    /// (etapa 8: o diferencial prova tambem o estado do mapper).
    pub bancos_prg: (u16, u16),
    /// Bancos fisicos de CHR de 4 KiB mapeados em $0000/$1000 da PPU.
    pub bancos_chr_4k: (u16, u16),
}

/// Trace acumulado de uma execucao do oraculo: o que de fato executou.
/// Alimenta a descoberta guiada e a resolucao de saltos indiretos.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// Enderecos de CPU de todas as instrucoes executadas ao menos uma vez.
    pub executados: BTreeSet<u16>,
    /// Contagem de execucoes por endereco.
    pub contagem: BTreeMap<u16, u64>,
    /// Saltos indiretos (JMP (ptr) e RTS-truque nao incluido): endereco da
    /// instrucao -> alvos observados.
    pub saltos_indiretos: BTreeMap<u16, BTreeSet<u16>>,
    pub total_instrucoes: u64,
    pub total_quadros: u64,
    /// Etapa 8: executados qualificados por banco fisico
    /// (banco, endereco canonico). E a identidade real do codigo nos
    /// mappers com troca de banco; os campos so-endereco acima ficam
    /// para relatorios antigos.
    pub executados_banco: BTreeSet<(u16, u16)>,
    pub contagem_banco: BTreeMap<(u16, u16), u64>,
    pub saltos_indiretos_banco: BTreeMap<(u16, u16), BTreeSet<u16>>,
}

/// Botoes do joypad 1, nos bits da ordem de leitura do NES.
pub mod botoes {
    pub const A: u8 = 0x01;
    pub const B: u8 = 0x02;
    pub const SELECT: u8 = 0x04;
    pub const START: u8 = 0x08;
    pub const CIMA: u8 = 0x10;
    pub const BAIXO: u8 = 0x20;
    pub const ESQUERDA: u8 = 0x40;
    pub const DIREITA: u8 = 0x80;
}

/// Roteiro de entradas deterministico usado na validacao e no relatorio:
/// titulo parado, Start, partida com direcional variando. Devolve os botoes
/// do quadro `numero` (0-based). Compartilhado por oraculo e IR para o
/// diferencial comparar exatamente a mesma entrada.
pub fn roteiro_botoes(quadro: u64) -> u8 {
    match quadro {
        0..=119 => 0,
        120..=129 => botoes::START,
        130..=179 => 0,
        _ => {
            // Partida: alterna direcoes e A em blocos de 45 quadros.
            match ((quadro - 180) / 45) % 6 {
                0 => botoes::DIREITA,
                1 => botoes::DIREITA | botoes::A,
                2 => botoes::ESQUERDA,
                3 => botoes::CIMA,
                4 => botoes::BAIXO,
                _ => 0,
            }
        }
    }
}
