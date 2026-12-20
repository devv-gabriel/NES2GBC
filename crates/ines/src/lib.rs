// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Parser iNES / NES 2.0.
//!
//! Este crate nao interpreta o jogo: ele apenas valida o cabecalho e separa
//! PRG ROM, CHR ROM e o treinador opcional, sem copiar bytes alem do
//! necessario para o restante do pipeline trabalhar com dados proprios.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Espelhamento {
    Horizontal,
    Vertical,
    QuatroTelas,
}

impl fmt::Display for Espelhamento {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Horizontal => write!(f, "horizontal"),
            Self::Vertical => write!(f, "vertical"),
            Self::QuatroTelas => write!(f, "quatro telas"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cabecalho {
    pub tamanho_prg: usize,
    pub tamanho_chr: usize,
    pub mapper: u16,
    pub submapper: u8,
    pub espelhamento: Espelhamento,
    pub bateria: bool,
    pub treinador: bool,
    pub nes2: bool,
    pub bytes_extras: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rom {
    pub cabecalho: Cabecalho,
    pub prg: Vec<u8>,
    pub chr: Vec<u8>,
    pub treinador: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Erro {
    ArquivoCurto { tamanho: usize },
    AssinaturaInvalida,
    PrgVazia,
    Truncado { esperado: usize, recebido: usize },
    TamanhoInvalido(&'static str),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ArquivoCurto { tamanho } => {
                write!(f, "arquivo curto demais para um cabecalho iNES: {tamanho} byte(s)")
            }
            Self::AssinaturaInvalida => write!(f, "assinatura iNES invalida (esperado NES\\x1a)"),
            Self::PrgVazia => write!(f, "o cabecalho declara PRG ROM vazia"),
            Self::Truncado { esperado, recebido } => write!(
                f,
                "ROM truncada: o cabecalho exige {esperado} bytes, o arquivo tem {recebido}"
            ),
            Self::TamanhoInvalido(campo) => write!(f, "tamanho invalido no campo {campo}"),
        }
    }
}

impl std::error::Error for Erro {}

/// Tamanho no formato NES 2.0: parte baixa, parte alta de 4 bits e, quando a
/// parte alta e 0xF, o formato expoente-multiplicador.
fn tamanho_nes2(parte_baixa: u8, parte_alta: u8, unidade: usize, campo: &'static str) -> Result<usize, Erro> {
    if parte_alta == 0x0f {
        // EEEE MMxx: tamanho = 2^E * (2*M + 1). Os dois bits baixos sao ignorados.
        let expoente = (parte_baixa >> 2) as u32;
        let multiplicador = (parte_baixa & 0b11) as usize;
        let base = 1usize
            .checked_shl(expoente)
            .ok_or(Erro::TamanhoInvalido(campo))?;
        base.checked_mul(2 * multiplicador + 1)
            .ok_or(Erro::TamanhoInvalido(campo))
    } else {
        let unidades = ((parte_alta as usize) << 8) | parte_baixa as usize;
        unidades
            .checked_mul(unidade)
            .ok_or(Erro::TamanhoInvalido(campo))
    }
}

pub fn analisar(bytes: &[u8]) -> Result<Rom, Erro> {
    if bytes.len() < 16 {
        return Err(Erro::ArquivoCurto { tamanho: bytes.len() });
    }
    if &bytes[0..4] != b"NES\x1a" {
        return Err(Erro::AssinaturaInvalida);
    }

    let flags6 = bytes[6];
    let flags7 = bytes[7];
    let nes2 = flags7 & 0x0c == 0x08;

    let (tamanho_prg, tamanho_chr, mapper, submapper) = if nes2 {
        (
            tamanho_nes2(bytes[4], bytes[9] & 0x0f, 16 * 1024, "PRG")?,
            tamanho_nes2(bytes[5], bytes[9] >> 4, 8 * 1024, "CHR")?,
            ((flags6 >> 4) as u16)
                | ((flags7 & 0xf0) as u16)
                | (((bytes[8] & 0x0f) as u16) << 8),
            bytes[8] >> 4,
        )
    } else {
        (
            bytes[4] as usize * 16 * 1024,
            bytes[5] as usize * 8 * 1024,
            ((flags6 >> 4) as u16) | ((flags7 & 0xf0) as u16),
            0,
        )
    };

    if tamanho_prg == 0 {
        return Err(Erro::PrgVazia);
    }

    let tem_treinador = flags6 & 0x04 != 0;
    let tamanho_treinador = if tem_treinador { 512 } else { 0 };
    let esperado = 16usize
        .checked_add(tamanho_treinador)
        .and_then(|n| n.checked_add(tamanho_prg))
        .and_then(|n| n.checked_add(tamanho_chr))
        .ok_or(Erro::TamanhoInvalido("total"))?;

    if bytes.len() < esperado {
        return Err(Erro::Truncado {
            esperado,
            recebido: bytes.len(),
        });
    }

    let inicio_treinador = 16;
    let inicio_prg = inicio_treinador + tamanho_treinador;
    let inicio_chr = inicio_prg + tamanho_prg;

    let espelhamento = if flags6 & 0x08 != 0 {
        Espelhamento::QuatroTelas
    } else if flags6 & 0x01 != 0 {
        Espelhamento::Vertical
    } else {
        Espelhamento::Horizontal
    };

    Ok(Rom {
        cabecalho: Cabecalho {
            tamanho_prg,
            tamanho_chr,
            mapper,
            submapper,
            espelhamento,
            bateria: flags6 & 0x02 != 0,
            treinador: tem_treinador,
            nes2,
            bytes_extras: bytes.len() - esperado,
        },
        treinador: bytes[inicio_treinador..inicio_prg].to_vec(),
        prg: bytes[inicio_prg..inicio_chr].to_vec(),
        chr: bytes[inicio_chr..esperado].to_vec(),
    })
}

/// Nome conhecido de alguns mappers, apenas para relatorio. Mapper
/// desconhecido continua sendo aceito pelo parser; quem decide se sabe
/// traduzir e o estagio de descoberta.
pub fn nome_mapper(mapper: u16) -> &'static str {
    match mapper {
        0 => "NROM",
        1 => "MMC1",
        2 => "UxROM",
        3 => "CNROM",
        4 => "MMC3",
        7 => "AxROM",
        9 => "MMC2",
        10 => "MMC4",
        _ => "desconhecido para o nes2gbc",
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rom_minima() -> Vec<u8> {
        let mut bytes = vec![0u8; 16 + 16 * 1024 + 8 * 1024];
        bytes[0..4].copy_from_slice(b"NES\x1a");
        bytes[4] = 1; // 16 KiB de PRG
        bytes[5] = 1; // 8 KiB de CHR
        bytes
    }

    #[test]
    fn analisa_nrom() {
        let rom = analisar(&rom_minima()).unwrap();
        assert_eq!(rom.cabecalho.mapper, 0);
        assert_eq!(rom.prg.len(), 16 * 1024);
        assert_eq!(rom.chr.len(), 8 * 1024);
        assert!(!rom.cabecalho.nes2);
    }

    #[test]
    fn rejeita_assinatura_errada() {
        let mut bytes = rom_minima();
        bytes[0] = b'X';
        assert_eq!(analisar(&bytes), Err(Erro::AssinaturaInvalida));
    }

    #[test]
    fn rejeita_truncada() {
        let bytes = rom_minima();
        assert!(matches!(
            analisar(&bytes[..100]),
            Err(Erro::Truncado { .. })
        ));
    }

    #[test]
    fn le_mapper_e_submapper_nes2() {
        let mut bytes = rom_minima();
        bytes[6] = 0x40; // nibble baixo do mapper = 4
        bytes[7] = 0x08; // NES 2.0
        bytes[8] = 0x21; // submapper 2, bit alto do mapper = 1
        let rom = analisar(&bytes).unwrap();
        assert!(rom.cabecalho.nes2);
        assert_eq!(rom.cabecalho.mapper, 0x104);
        assert_eq!(rom.cabecalho.submapper, 2);
    }

    #[test]
    fn treinador_desloca_a_prg() {
        let mut bytes = vec![0u8; 16 + 512 + 16 * 1024];
        bytes[0..4].copy_from_slice(b"NES\x1a");
        bytes[4] = 1;
        bytes[6] = 0x04;
        bytes[16] = 0xaa;
        bytes[16 + 512] = 0xbb;
        let rom = analisar(&bytes).unwrap();
        assert_eq!(rom.treinador[0], 0xaa);
        assert_eq!(rom.prg[0], 0xbb);
    }
}
