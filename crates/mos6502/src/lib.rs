// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Decodificador dos opcodes oficiais do MOS 6502 (variante 2A03 do NES).
//!
//! Opcode ilegal nao e "instrucao exotica" nesta fase: ele e evidencia de que
//! a regiao provavelmente e dado, e o estagio de descoberta para ali.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mnemonico {
    Adc, And, Asl, Bcc, Bcs, Beq, Bit, Bmi, Bne, Bpl, Brk, Bvc, Bvs,
    Clc, Cld, Cli, Clv, Cmp, Cpx, Cpy, Dec, Dex, Dey, Eor, Inc, Inx, Iny,
    Jmp, Jsr, Lda, Ldx, Ldy, Lsr, Nop, Ora, Pha, Php, Pla, Plp, Rol, Ror,
    Rti, Rts, Sbc, Sec, Sed, Sei, Sta, Stx, Sty, Tax, Tay, Tsx, Txa, Txs, Tya,
}

impl Mnemonico {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Adc => "ADC", Self::And => "AND", Self::Asl => "ASL",
            Self::Bcc => "BCC", Self::Bcs => "BCS", Self::Beq => "BEQ",
            Self::Bit => "BIT", Self::Bmi => "BMI", Self::Bne => "BNE",
            Self::Bpl => "BPL", Self::Brk => "BRK", Self::Bvc => "BVC",
            Self::Bvs => "BVS", Self::Clc => "CLC", Self::Cld => "CLD",
            Self::Cli => "CLI", Self::Clv => "CLV", Self::Cmp => "CMP",
            Self::Cpx => "CPX", Self::Cpy => "CPY", Self::Dec => "DEC",
            Self::Dex => "DEX", Self::Dey => "DEY", Self::Eor => "EOR",
            Self::Inc => "INC", Self::Inx => "INX", Self::Iny => "INY",
            Self::Jmp => "JMP", Self::Jsr => "JSR", Self::Lda => "LDA",
            Self::Ldx => "LDX", Self::Ldy => "LDY", Self::Lsr => "LSR",
            Self::Nop => "NOP", Self::Ora => "ORA", Self::Pha => "PHA",
            Self::Php => "PHP", Self::Pla => "PLA", Self::Plp => "PLP",
            Self::Rol => "ROL", Self::Ror => "ROR", Self::Rti => "RTI",
            Self::Rts => "RTS", Self::Sbc => "SBC", Self::Sec => "SEC",
            Self::Sed => "SED", Self::Sei => "SEI", Self::Sta => "STA",
            Self::Stx => "STX", Self::Sty => "STY", Self::Tax => "TAX",
            Self::Tay => "TAY", Self::Tsx => "TSX", Self::Txa => "TXA",
            Self::Txs => "TXS", Self::Tya => "TYA",
        }
    }

    pub fn eh_desvio_condicional(self) -> bool {
        matches!(
            self,
            Self::Bcc | Self::Bcs | Self::Beq | Self::Bmi
                | Self::Bne | Self::Bpl | Self::Bvc | Self::Bvs
        )
    }

    /// Instrucao que nao cai para a seguinte sem um retorno/salto conhecido.
    pub fn eh_terminador(self) -> bool {
        matches!(self, Self::Jmp | Self::Rts | Self::Rti | Self::Brk)
            || self.eh_desvio_condicional()
    }
}

impl fmt::Display for Mnemonico {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.nome())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModoEndereco {
    Implicito,
    Acumulador,
    Imediato,
    PaginaZero,
    PaginaZeroX,
    PaginaZeroY,
    Absoluto,
    AbsolutoX,
    AbsolutoY,
    Indireto,
    IndiretoX,
    IndiretoY,
    Relativo,
}

impl ModoEndereco {
    pub fn tamanho(self) -> u8 {
        match self {
            Self::Implicito | Self::Acumulador => 1,
            Self::Imediato
            | Self::PaginaZero
            | Self::PaginaZeroX
            | Self::PaginaZeroY
            | Self::IndiretoX
            | Self::IndiretoY
            | Self::Relativo => 2,
            Self::Absoluto | Self::AbsolutoX | Self::AbsolutoY | Self::Indireto => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entrada {
    pub mnemonico: Mnemonico,
    pub modo: ModoEndereco,
    pub ciclos: u8,
    pub ciclo_extra_pagina: bool,
}

include!("tabela.rs");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instrucao {
    pub codigo: u8,
    pub mnemonico: Mnemonico,
    pub modo: ModoEndereco,
    /// Byte (modos de 2 bytes) ou endereco de 16 bits (modos de 3 bytes).
    pub operando: u16,
    pub tamanho: u8,
    pub ciclos: u8,
    pub ciclo_extra_pagina: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erro {
    OpcodeIlegal(u8),
    BytesInsuficientes { codigo: u8, necessario: u8, disponivel: usize },
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpcodeIlegal(codigo) => write!(f, "opcode ilegal 0x{codigo:02X}"),
            Self::BytesInsuficientes { codigo, necessario, disponivel } => write!(
                f,
                "instrucao 0x{codigo:02X} precisa de {necessario} bytes, restam {disponivel}"
            ),
        }
    }
}

impl std::error::Error for Erro {}

pub fn decodificar(bytes: &[u8]) -> Result<Instrucao, Erro> {
    let Some(&codigo) = bytes.first() else {
        return Err(Erro::BytesInsuficientes { codigo: 0, necessario: 1, disponivel: 0 });
    };
    let entrada = entrada(codigo).ok_or(Erro::OpcodeIlegal(codigo))?;
    let tamanho = entrada.modo.tamanho();
    if bytes.len() < tamanho as usize {
        return Err(Erro::BytesInsuficientes {
            codigo,
            necessario: tamanho,
            disponivel: bytes.len(),
        });
    }
    let operando = match tamanho {
        1 => 0,
        2 => bytes[1] as u16,
        _ => u16::from_le_bytes([bytes[1], bytes[2]]),
    };
    Ok(Instrucao {
        codigo,
        mnemonico: entrada.mnemonico,
        modo: entrada.modo,
        operando,
        tamanho,
        ciclos: entrada.ciclos,
        ciclo_extra_pagina: entrada.ciclo_extra_pagina,
    })
}

pub fn eh_oficial(codigo: u8) -> bool {
    entrada(codigo).is_some()
}

impl Instrucao {
    /// Destino de um desvio relativo executado em `endereco`.
    pub fn destino_desvio(&self, endereco: u16) -> Option<u16> {
        if self.modo != ModoEndereco::Relativo {
            return None;
        }
        let deslocamento = self.operando as u8 as i8 as i32;
        let seguinte = endereco as i32 + self.tamanho as i32;
        u16::try_from(seguinte + deslocamento).ok()
    }

    /// Texto de desmontagem, por exemplo `LDA #$10` ou `JMP ($FFFC)`.
    pub fn formatar(&self, endereco: u16) -> String {
        let nome = self.mnemonico.nome();
        let op = self.operando;
        match self.modo {
            ModoEndereco::Implicito => nome.to_string(),
            ModoEndereco::Acumulador => format!("{nome} A"),
            ModoEndereco::Imediato => format!("{nome} #${op:02X}"),
            ModoEndereco::PaginaZero => format!("{nome} ${op:02X}"),
            ModoEndereco::PaginaZeroX => format!("{nome} ${op:02X},X"),
            ModoEndereco::PaginaZeroY => format!("{nome} ${op:02X},Y"),
            ModoEndereco::Absoluto => format!("{nome} ${op:04X}"),
            ModoEndereco::AbsolutoX => format!("{nome} ${op:04X},X"),
            ModoEndereco::AbsolutoY => format!("{nome} ${op:04X},Y"),
            ModoEndereco::Indireto => format!("{nome} (${op:04X})"),
            ModoEndereco::IndiretoX => format!("{nome} (${op:02X},X)"),
            ModoEndereco::IndiretoY => format!("{nome} (${op:02X}),Y"),
            ModoEndereco::Relativo => match self.destino_desvio(endereco) {
                Some(destino) => format!("{nome} ${destino:04X}"),
                None => format!("{nome} (fora do espaco de 16 bits)"),
            },
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tabela_tem_151_opcodes_oficiais() {
        let total = (0..=255u8).filter(|&c| eh_oficial(c)).count();
        assert_eq!(total, 151);
    }

    #[test]
    fn decodifica_e_formata() {
        let ins = decodificar(&[0xa9, 0x10]).unwrap();
        assert_eq!(ins.mnemonico, Mnemonico::Lda);
        assert_eq!(ins.formatar(0xc000), "LDA #$10");

        let ins = decodificar(&[0x6c, 0xfc, 0xff]).unwrap();
        assert_eq!(ins.formatar(0xc000), "JMP ($FFFC)");
    }

    #[test]
    fn desvio_relativo_para_tras() {
        // BNE -4 a partir de $C010 cai em $C00E.
        let ins = decodificar(&[0xd0, 0xfc]).unwrap();
        assert_eq!(ins.destino_desvio(0xc010), Some(0xc00e));
    }

    #[test]
    fn opcode_ilegal_e_erro() {
        assert_eq!(decodificar(&[0x02]), Err(Erro::OpcodeIlegal(0x02)));
        assert_eq!(decodificar(&[0xff]), Err(Erro::OpcodeIlegal(0xff)));
    }

    #[test]
    fn instrucao_cortada_e_erro() {
        assert!(matches!(
            decodificar(&[0xad, 0x00]),
            Err(Erro::BytesInsuficientes { .. })
        ));
    }
}
