// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! IR semântica explícita em pt-BR e o elevador que a produz.
//!
//! A elevação combina duas evidências, sem chute silencioso:
//!
//! 1. a descoberta estática de [`descobrir::descobrir`] (vetores, desvios,
//!    chamadas, tabelas de salto detectadas);
//! 2. o [`Trace`] do oráculo, quando fornecido: **todo** endereço executado
//!    entra na IR. Endereço executado fora da PRG ROM ou que não decodifica
//!    como opcode oficial é erro declarado de [`elevar`], porque um programa
//!    elevado incompleto fingindo estar completo seria pior que nenhum.
//!
//! No NROM de 16 KiB, $8000-$BFFF é espelho de $C000-$FFFF. Os endereços dos
//! nós são canônicos (janela alta), como em `descobrir`; os operandos de
//! salto/chamada guardam o endereço exatamente como escrito no ROM, para o
//! interpretador reproduzir o PC (e os endereços de retorno na pilha) que a
//! CPU real veria ao executar pela janela espelhada.

use std::collections::{BTreeMap, BTreeSet};

use descobrir::{Local, TipoAresta};
use mos6502::{Instrucao, Mnemonico, ModoEndereco};

use crate::Trace;

/// De onde um valor é lido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonte {
    Imediato(u8),
    PaginaZero(u8),
    PaginaZeroX(u8),
    PaginaZeroY(u8),
    Absoluto(u16),
    AbsolutoX(u16),
    AbsolutoY(u16),
    /// `($nn,X)`: ponteiro na página zero deslocado por X.
    IndiretoX(u8),
    /// `($nn),Y`: ponteiro na página zero, resultado deslocado por Y.
    IndiretoY(u8),
    Acumulador,
}

impl Fonte {
    pub fn descrever(&self) -> String {
        match self {
            Self::Imediato(valor) => format!("#${valor:02X}"),
            Self::PaginaZero(endereco) => format!("${endereco:02X}"),
            Self::PaginaZeroX(endereco) => format!("${endereco:02X},X"),
            Self::PaginaZeroY(endereco) => format!("${endereco:02X},Y"),
            Self::Absoluto(endereco) => format!("${endereco:04X}"),
            Self::AbsolutoX(endereco) => format!("${endereco:04X},X"),
            Self::AbsolutoY(endereco) => format!("${endereco:04X},Y"),
            Self::IndiretoX(endereco) => format!("(${endereco:02X},X)"),
            Self::IndiretoY(endereco) => format!("(${endereco:02X}),Y"),
            Self::Acumulador => "A".to_string(),
        }
    }

    /// Endereço conhecido estaticamente, quando o modo não depende de
    /// registrador nem de ponteiro em memória.
    pub fn endereco_estatico(&self) -> Option<u16> {
        match self {
            Self::PaginaZero(endereco) => Some(*endereco as u16),
            Self::Absoluto(endereco) => Some(*endereco),
            _ => None,
        }
    }
}

/// Para onde um valor é escrito (sem imediato nem acumulador).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destino {
    PaginaZero(u8),
    PaginaZeroX(u8),
    PaginaZeroY(u8),
    Absoluto(u16),
    AbsolutoX(u16),
    AbsolutoY(u16),
    IndiretoX(u8),
    IndiretoY(u8),
}

impl Destino {
    pub fn descrever(&self) -> String {
        match self {
            Self::PaginaZero(endereco) => format!("${endereco:02X}"),
            Self::PaginaZeroX(endereco) => format!("${endereco:02X},X"),
            Self::PaginaZeroY(endereco) => format!("${endereco:02X},Y"),
            Self::Absoluto(endereco) => format!("${endereco:04X}"),
            Self::AbsolutoX(endereco) => format!("${endereco:04X},X"),
            Self::AbsolutoY(endereco) => format!("${endereco:04X},Y"),
            Self::IndiretoX(endereco) => format!("(${endereco:02X},X)"),
            Self::IndiretoY(endereco) => format!("(${endereco:02X}),Y"),
        }
    }

    pub fn endereco_estatico(&self) -> Option<u16> {
        match self {
            Self::PaginaZero(endereco) => Some(*endereco as u16),
            Self::Absoluto(endereco) => Some(*endereco),
            _ => None,
        }
    }

    /// A mesma posição vista como fonte (para operações de leitura+escrita).
    pub fn como_fonte(&self) -> Fonte {
        match *self {
            Self::PaginaZero(endereco) => Fonte::PaginaZero(endereco),
            Self::PaginaZeroX(endereco) => Fonte::PaginaZeroX(endereco),
            Self::PaginaZeroY(endereco) => Fonte::PaginaZeroY(endereco),
            Self::Absoluto(endereco) => Fonte::Absoluto(endereco),
            Self::AbsolutoX(endereco) => Fonte::AbsolutoX(endereco),
            Self::AbsolutoY(endereco) => Fonte::AbsolutoY(endereco),
            Self::IndiretoX(endereco) => Fonte::IndiretoX(endereco),
            Self::IndiretoY(endereco) => Fonte::IndiretoY(endereco),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registrador {
    A,
    X,
    Y,
}

impl Registrador {
    pub fn nome(&self) -> &'static str {
        match self {
            Self::A => "A",
            Self::X => "X",
            Self::Y => "Y",
        }
    }
}

/// Alvo de deslocamento/rotação: o acumulador ou uma posição de memória
/// (lida, modificada e escrita de volta).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlvoDeslocamento {
    Acumulador,
    Memoria(Destino),
}

impl AlvoDeslocamento {
    pub fn descrever(&self) -> String {
        match self {
            Self::Acumulador => "A".to_string(),
            Self::Memoria(destino) => destino.descrever(),
        }
    }
}

/// Condição de um desvio condicional, nomeada pelo significado da flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condicao {
    /// BCC: carry limpo.
    CarryLimpo,
    /// BCS: carry definido.
    CarryDefinido,
    /// BEQ: zero definido (igual).
    Igual,
    /// BNE: zero limpo (diferente).
    Diferente,
    /// BMI: negativo definido.
    Negativo,
    /// BPL: negativo limpo (positivo ou zero).
    PositivoOuZero,
    /// BVC: estouro limpo.
    EstouroLimpo,
    /// BVS: estouro definido.
    EstouroDefinido,
}

impl Condicao {
    pub fn descrever(&self) -> &'static str {
        match self {
            Self::CarryLimpo => "carry limpo",
            Self::CarryDefinido => "carry definido",
            Self::Igual => "igual (zero definido)",
            Self::Diferente => "diferente (zero limpo)",
            Self::Negativo => "negativo",
            Self::PositivoOuZero => "positivo ou zero",
            Self::EstouroLimpo => "sem estouro",
            Self::EstouroDefinido => "com estouro",
        }
    }
}

/// Operação semântica: o que a instrução faz, agrupado por significado e
/// não por opcode. Cobre os 56 mnemônicos oficiais.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operacao {
    Carregar(Registrador, Fonte),
    Armazenar(Registrador, Destino),
    /// TAX/TAY/TXA/TYA.
    Transferir { de: Registrador, para: Registrador },
    /// TXS (não mexe nas flags).
    TransferirParaPilha,
    /// TSX.
    TransferirDaPilha,
    /// ADC.
    SomarComCarry(Fonte),
    /// SBC (aritmética binária; o 2A03 não tem modo decimal).
    SubtrairComCarry(Fonte),
    /// AND.
    ELogico(Fonte),
    /// ORA.
    OuLogico(Fonte),
    /// EOR.
    OuExclusivo(Fonte),
    /// CMP/CPX/CPY.
    Comparar(Registrador, Fonte),
    /// BIT: Z de (A & M), N e V dos bits 7 e 6 de M.
    TestarBits(Fonte),
    /// ASL.
    DeslocarEsquerda(AlvoDeslocamento),
    /// LSR.
    DeslocarDireita(AlvoDeslocamento),
    /// ROL.
    RotacionarEsquerda(AlvoDeslocamento),
    /// ROR.
    RotacionarDireita(AlvoDeslocamento),
    /// INC (memória).
    IncrementarMemoria(Destino),
    /// DEC (memória).
    DecrementarMemoria(Destino),
    /// INX/INY.
    IncrementarRegistrador(Registrador),
    /// DEX/DEY.
    DecrementarRegistrador(Registrador),
    /// PHA.
    EmpilharA,
    /// PHP (empilha com B e U definidos).
    EmpilharStatus,
    /// PLA.
    DesempilharA,
    /// PLP (B é descartado, U fica definido).
    DesempilharStatus,
    DesviarSe { condicao: Condicao, destino: u16 },
    /// JMP absoluto; destino como escrito no ROM.
    Saltar(u16),
    /// JMP (ponteiro), com o bug de página do 6502 original.
    SaltarIndireto(u16),
    /// JSR; destino como escrito no ROM.
    Chamar(u16),
    /// RTS.
    Retornar,
    /// RTI.
    RetornarInterrupcao,
    /// BRK: empilha PC+2 e status com B definido, salta pelo vetor IRQ.
    Interromper,
    /// CLC.
    LimparCarry,
    /// SEC.
    DefinirCarry,
    /// CLD.
    LimparDecimal,
    /// SED (a flag existe; a aritmética do 2A03 ignora).
    DefinirDecimal,
    /// CLI.
    PermitirInterrupcoes,
    /// SEI.
    InibirInterrupcoes,
    /// CLV.
    LimparEstouro,
    /// NOP.
    SemOperacao,
}

impl Operacao {
    pub fn descrever(&self) -> String {
        match self {
            Self::Carregar(registrador, fonte) => {
                format!("carregar {} de {}", registrador.nome(), fonte.descrever())
            }
            Self::Armazenar(registrador, destino) => {
                format!("armazenar {} em {}", registrador.nome(), destino.descrever())
            }
            Self::Transferir { de, para } => {
                format!("transferir {} para {}", de.nome(), para.nome())
            }
            Self::TransferirParaPilha => "transferir X para o ponteiro da pilha".to_string(),
            Self::TransferirDaPilha => "transferir o ponteiro da pilha para X".to_string(),
            Self::SomarComCarry(fonte) => format!("somar {} a A com carry", fonte.descrever()),
            Self::SubtrairComCarry(fonte) => {
                format!("subtrair {} de A com carry", fonte.descrever())
            }
            Self::ELogico(fonte) => format!("A = A E {}", fonte.descrever()),
            Self::OuLogico(fonte) => format!("A = A OU {}", fonte.descrever()),
            Self::OuExclusivo(fonte) => format!("A = A OU-exclusivo {}", fonte.descrever()),
            Self::Comparar(registrador, fonte) => {
                format!("comparar {} com {}", registrador.nome(), fonte.descrever())
            }
            Self::TestarBits(fonte) => format!("testar bits de {} contra A", fonte.descrever()),
            Self::DeslocarEsquerda(alvo) => {
                format!("deslocar {} para a esquerda", alvo.descrever())
            }
            Self::DeslocarDireita(alvo) => {
                format!("deslocar {} para a direita", alvo.descrever())
            }
            Self::RotacionarEsquerda(alvo) => {
                format!("rotacionar {} para a esquerda pelo carry", alvo.descrever())
            }
            Self::RotacionarDireita(alvo) => {
                format!("rotacionar {} para a direita pelo carry", alvo.descrever())
            }
            Self::IncrementarMemoria(destino) => {
                format!("incrementar a memória em {}", destino.descrever())
            }
            Self::DecrementarMemoria(destino) => {
                format!("decrementar a memória em {}", destino.descrever())
            }
            Self::IncrementarRegistrador(registrador) => {
                format!("incrementar {}", registrador.nome())
            }
            Self::DecrementarRegistrador(registrador) => {
                format!("decrementar {}", registrador.nome())
            }
            Self::EmpilharA => "empilhar A".to_string(),
            Self::EmpilharStatus => "empilhar o status".to_string(),
            Self::DesempilharA => "desempilhar para A".to_string(),
            Self::DesempilharStatus => "desempilhar para o status".to_string(),
            Self::DesviarSe { condicao, destino } => {
                format!("desviar para ${destino:04X} se {}", condicao.descrever())
            }
            Self::Saltar(destino) => format!("saltar para ${destino:04X}"),
            Self::SaltarIndireto(ponteiro) => {
                format!("saltar para o endereço guardado em (${ponteiro:04X})")
            }
            Self::Chamar(destino) => format!("chamar a sub-rotina em ${destino:04X}"),
            Self::Retornar => "retornar da sub-rotina".to_string(),
            Self::RetornarInterrupcao => "retornar da interrupção".to_string(),
            Self::Interromper => "interromper (BRK)".to_string(),
            Self::LimparCarry => "limpar o carry".to_string(),
            Self::DefinirCarry => "definir o carry".to_string(),
            Self::LimparDecimal => "limpar a flag decimal".to_string(),
            Self::DefinirDecimal => "definir a flag decimal".to_string(),
            Self::PermitirInterrupcoes => "permitir interrupções (limpar I)".to_string(),
            Self::InibirInterrupcoes => "inibir interrupções (definir I)".to_string(),
            Self::LimparEstouro => "limpar a flag de estouro".to_string(),
            Self::SemOperacao => "sem operação".to_string(),
        }
    }

    /// A operação encerra o bloco básico (não cai para a instrução seguinte
    /// sem passar por um retorno ou por um alvo conhecido)?
    pub fn eh_terminadora(&self) -> bool {
        matches!(
            self,
            Self::DesviarSe { .. }
                | Self::Saltar(_)
                | Self::SaltarIndireto(_)
                | Self::Retornar
                | Self::RetornarInterrupcao
                | Self::Interromper
        )
    }
}

/// Efeito sobre dispositivo classificado estaticamente, quando o endereço é
/// conhecido sem executar. É a ponte entre a IR e o modelo de hardware: diz
/// *o que* a instrução toca, não só o endereço cru.
///
/// Leitura de registrador só-escrita da PPU (e escrita em $2002) não tem
/// efeito colateral e classifica como [`EfeitoClassificado::Nenhum`].
/// Operação de leitura+escrita (INC/ASL/... em memória) classifica pelo lado
/// que tem efeito: a escrita, exceto em $2002/$4015, onde a leitura é o
/// efeito (a escrita em $2002 é ignorada; em $4015 os dois lados têm efeito
/// e classifica pela escrita).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EfeitoClassificado {
    /// Escrita em $2000 (controle da PPU: NMI, tamanho de sprite, base...).
    DefinirControlePpu,
    /// Escrita em $2001 (máscara: renderização, cores).
    DefinirMascaraPpu,
    /// Leitura de $2002 (estado; limpa vblank e o latch de escrita).
    LerEstadoPpu,
    /// Acesso a $2003 (endereço OAM) ou $2004 (dado OAM).
    AcessarOam,
    /// Escrita em $2005 (rolagem X/Y pelo latch).
    DefinirRolagem,
    /// Escrita em $2006 (endereço VRAM pelo latch).
    DefinirEnderecoVram,
    /// Acesso a $2007 (dado VRAM, com incremento do endereço).
    AcessarVram,
    /// Escrita em registrador da APU ($4000-$4013, $4015, $4017).
    EscritaApu(u16),
    /// Leitura de $4015 (estado da APU; limpa a flag de IRQ de quadro).
    LerEstadoApu,
    /// Escrita em $4014: DMA de uma página da CPU para a OAM.
    TransferirOam,
    /// Leitura de $4016 (porta 0) ou $4017 (porta 1) do joypad.
    LerJoypad(u8),
    /// Escrita em $4016 (latch/strobe do joypad).
    EscritaJoypad,
    /// Endereço calculado em execução (indexado/indireto) que pode cair num
    /// registrador de dispositivo: o efeito só se sabe executando.
    AcessoDinamico,
    Nenhum,
}

impl EfeitoClassificado {
    pub fn descrever(&self) -> String {
        match self {
            Self::DefinirControlePpu => "definir o controle da PPU ($2000)".to_string(),
            Self::DefinirMascaraPpu => "definir a máscara da PPU ($2001)".to_string(),
            Self::LerEstadoPpu => "ler o estado da PPU ($2002)".to_string(),
            Self::AcessarOam => "acessar a OAM ($2003/$2004)".to_string(),
            Self::DefinirRolagem => "definir a rolagem ($2005)".to_string(),
            Self::DefinirEnderecoVram => "definir o endereço da VRAM ($2006)".to_string(),
            Self::AcessarVram => "acessar a VRAM ($2007)".to_string(),
            Self::EscritaApu(registrador) => {
                format!("escrever no registrador da APU ${registrador:04X}")
            }
            Self::LerEstadoApu => "ler o estado da APU ($4015)".to_string(),
            Self::TransferirOam => "transferir página para a OAM por DMA ($4014)".to_string(),
            Self::LerJoypad(porta) => format!("ler o joypad da porta {porta}"),
            Self::EscritaJoypad => "escrever no latch do joypad ($4016)".to_string(),
            Self::AcessoDinamico => {
                "acesso dinâmico que pode cair em registrador de dispositivo".to_string()
            }
            Self::Nenhum => "nenhum".to_string(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NaturezaAcesso {
    Leitura,
    Escrita,
    LeituraEscrita,
    SemAcesso,
}

fn natureza(mnemonico: Mnemonico, modo: ModoEndereco) -> NaturezaAcesso {
    use Mnemonico::*;
    match mnemonico {
        Sta | Stx | Sty => NaturezaAcesso::Escrita,
        Asl | Lsr | Rol | Ror | Inc | Dec => {
            if modo == ModoEndereco::Acumulador {
                NaturezaAcesso::SemAcesso
            } else {
                NaturezaAcesso::LeituraEscrita
            }
        }
        Lda | Ldx | Ldy | Adc | Sbc | And | Ora | Eor | Cmp | Cpx | Cpy | Bit => {
            if modo == ModoEndereco::Imediato {
                NaturezaAcesso::SemAcesso
            } else {
                NaturezaAcesso::Leitura
            }
        }
        _ => NaturezaAcesso::SemAcesso,
    }
}

/// Classifica o efeito de um acesso a um endereço estático conhecido.
fn classificar_endereco(endereco: u16, natureza: NaturezaAcesso) -> EfeitoClassificado {
    use EfeitoClassificado::*;
    use NaturezaAcesso::*;
    match endereco {
        0x2000..=0x3fff => match (endereco & 0x0007, natureza) {
            (0, Escrita | LeituraEscrita) => DefinirControlePpu,
            (1, Escrita | LeituraEscrita) => DefinirMascaraPpu,
            (2, Leitura | LeituraEscrita) => LerEstadoPpu,
            (3 | 4, _) => AcessarOam,
            (5, Escrita | LeituraEscrita) => DefinirRolagem,
            (6, Escrita | LeituraEscrita) => DefinirEnderecoVram,
            (7, _) => AcessarVram,
            // Leitura de registrador só-escrita / escrita em $2002: sem efeito.
            _ => Nenhum,
        },
        0x4000..=0x4013 => match natureza {
            Escrita | LeituraEscrita => EscritaApu(endereco),
            _ => Nenhum,
        },
        0x4014 => match natureza {
            Escrita | LeituraEscrita => TransferirOam,
            _ => Nenhum,
        },
        0x4015 => match natureza {
            Leitura => LerEstadoApu,
            Escrita | LeituraEscrita => EscritaApu(endereco),
            _ => Nenhum,
        },
        0x4016 => match natureza {
            Leitura => LerJoypad(0),
            Escrita | LeituraEscrita => EscritaJoypad,
            _ => Nenhum,
        },
        0x4017 => match natureza {
            Leitura => LerJoypad(1),
            Escrita | LeituraEscrita => EscritaApu(endereco),
            _ => Nenhum,
        },
        _ => Nenhum,
    }
}

/// O intervalo de endereços que um modo indexado pode alcançar toca algum
/// registrador de dispositivo ($2000-$3FFF ou $4000-$4017)?
fn faixa_toca_dispositivo(base: u16) -> bool {
    (0..=255u16).any(|deslocamento| {
        let endereco = base.wrapping_add(deslocamento);
        (0x2000..=0x3fff).contains(&endereco) || (0x4000..=0x4017).contains(&endereco)
    })
}

/// Classifica o efeito de uma instrução a partir de mnemônico, modo e
/// operando. Indexado cuja faixa alcançável não toca dispositivo (ex.:
/// `LDA $C000,X`) é [`EfeitoClassificado::Nenhum`]; indireto por ponteiro na
/// página zero pode apontar para qualquer lugar e é sempre dinâmico.
pub fn classificar_efeito(instrucao: &Instrucao) -> EfeitoClassificado {
    let natureza = natureza(instrucao.mnemonico, instrucao.modo);
    if natureza == NaturezaAcesso::SemAcesso {
        return EfeitoClassificado::Nenhum;
    }
    match instrucao.modo {
        ModoEndereco::PaginaZero
        | ModoEndereco::PaginaZeroX
        | ModoEndereco::PaginaZeroY => EfeitoClassificado::Nenhum,
        ModoEndereco::Absoluto => classificar_endereco(instrucao.operando, natureza),
        ModoEndereco::AbsolutoX | ModoEndereco::AbsolutoY => {
            if faixa_toca_dispositivo(instrucao.operando) {
                EfeitoClassificado::AcessoDinamico
            } else {
                EfeitoClassificado::Nenhum
            }
        }
        ModoEndereco::IndiretoX | ModoEndereco::IndiretoY => EfeitoClassificado::AcessoDinamico,
        _ => EfeitoClassificado::Nenhum,
    }
}

fn fonte_de(instrucao: &Instrucao) -> Result<Fonte, String> {
    let operando = instrucao.operando;
    Ok(match instrucao.modo {
        ModoEndereco::Imediato => Fonte::Imediato(operando as u8),
        ModoEndereco::PaginaZero => Fonte::PaginaZero(operando as u8),
        ModoEndereco::PaginaZeroX => Fonte::PaginaZeroX(operando as u8),
        ModoEndereco::PaginaZeroY => Fonte::PaginaZeroY(operando as u8),
        ModoEndereco::Absoluto => Fonte::Absoluto(operando),
        ModoEndereco::AbsolutoX => Fonte::AbsolutoX(operando),
        ModoEndereco::AbsolutoY => Fonte::AbsolutoY(operando),
        ModoEndereco::IndiretoX => Fonte::IndiretoX(operando as u8),
        ModoEndereco::IndiretoY => Fonte::IndiretoY(operando as u8),
        ModoEndereco::Acumulador => Fonte::Acumulador,
        modo => {
            return Err(format!(
                "{} com modo {modo:?} nao tem fonte de valor",
                instrucao.mnemonico.nome()
            ))
        }
    })
}

fn destino_de(instrucao: &Instrucao) -> Result<Destino, String> {
    let operando = instrucao.operando;
    Ok(match instrucao.modo {
        ModoEndereco::PaginaZero => Destino::PaginaZero(operando as u8),
        ModoEndereco::PaginaZeroX => Destino::PaginaZeroX(operando as u8),
        ModoEndereco::PaginaZeroY => Destino::PaginaZeroY(operando as u8),
        ModoEndereco::Absoluto => Destino::Absoluto(operando),
        ModoEndereco::AbsolutoX => Destino::AbsolutoX(operando),
        ModoEndereco::AbsolutoY => Destino::AbsolutoY(operando),
        ModoEndereco::IndiretoX => Destino::IndiretoX(operando as u8),
        ModoEndereco::IndiretoY => Destino::IndiretoY(operando as u8),
        modo => {
            return Err(format!(
                "{} com modo {modo:?} nao tem destino de memoria",
                instrucao.mnemonico.nome()
            ))
        }
    })
}

fn alvo_de(instrucao: &Instrucao) -> Result<AlvoDeslocamento, String> {
    if instrucao.modo == ModoEndereco::Acumulador {
        Ok(AlvoDeslocamento::Acumulador)
    } else {
        Ok(AlvoDeslocamento::Memoria(destino_de(instrucao)?))
    }
}

/// Traduz uma instrução decodificada para a operação semântica.
/// `endereco` é o endereço canônico da instrução (para o destino do desvio).
pub fn operacao_de(endereco: u16, instrucao: &Instrucao) -> Result<Operacao, String> {
    use Mnemonico::*;
    use Registrador::*;
    let operacao = match instrucao.mnemonico {
        Lda => Operacao::Carregar(A, fonte_de(instrucao)?),
        Ldx => Operacao::Carregar(X, fonte_de(instrucao)?),
        Ldy => Operacao::Carregar(Y, fonte_de(instrucao)?),
        Sta => Operacao::Armazenar(A, destino_de(instrucao)?),
        Stx => Operacao::Armazenar(X, destino_de(instrucao)?),
        Sty => Operacao::Armazenar(Y, destino_de(instrucao)?),
        Tax => Operacao::Transferir { de: A, para: X },
        Tay => Operacao::Transferir { de: A, para: Y },
        Txa => Operacao::Transferir { de: X, para: A },
        Tya => Operacao::Transferir { de: Y, para: A },
        Txs => Operacao::TransferirParaPilha,
        Tsx => Operacao::TransferirDaPilha,
        Adc => Operacao::SomarComCarry(fonte_de(instrucao)?),
        Sbc => Operacao::SubtrairComCarry(fonte_de(instrucao)?),
        And => Operacao::ELogico(fonte_de(instrucao)?),
        Ora => Operacao::OuLogico(fonte_de(instrucao)?),
        Eor => Operacao::OuExclusivo(fonte_de(instrucao)?),
        Cmp => Operacao::Comparar(A, fonte_de(instrucao)?),
        Cpx => Operacao::Comparar(X, fonte_de(instrucao)?),
        Cpy => Operacao::Comparar(Y, fonte_de(instrucao)?),
        Bit => Operacao::TestarBits(fonte_de(instrucao)?),
        Asl => Operacao::DeslocarEsquerda(alvo_de(instrucao)?),
        Lsr => Operacao::DeslocarDireita(alvo_de(instrucao)?),
        Rol => Operacao::RotacionarEsquerda(alvo_de(instrucao)?),
        Ror => Operacao::RotacionarDireita(alvo_de(instrucao)?),
        Inc => Operacao::IncrementarMemoria(destino_de(instrucao)?),
        Dec => Operacao::DecrementarMemoria(destino_de(instrucao)?),
        Inx => Operacao::IncrementarRegistrador(X),
        Iny => Operacao::IncrementarRegistrador(Y),
        Dex => Operacao::DecrementarRegistrador(X),
        Dey => Operacao::DecrementarRegistrador(Y),
        Pha => Operacao::EmpilharA,
        Php => Operacao::EmpilharStatus,
        Pla => Operacao::DesempilharA,
        Plp => Operacao::DesempilharStatus,
        Bcc | Bcs | Beq | Bne | Bmi | Bpl | Bvc | Bvs => {
            let condicao = match instrucao.mnemonico {
                Bcc => Condicao::CarryLimpo,
                Bcs => Condicao::CarryDefinido,
                Beq => Condicao::Igual,
                Bne => Condicao::Diferente,
                Bmi => Condicao::Negativo,
                Bpl => Condicao::PositivoOuZero,
                Bvc => Condicao::EstouroLimpo,
                _ => Condicao::EstouroDefinido,
            };
            let destino = instrucao.destino_desvio(endereco).ok_or_else(|| {
                format!(
                    "desvio em ${endereco:04X} cai fora do espaco de 16 bits"
                )
            })?;
            Operacao::DesviarSe { condicao, destino }
        }
        Jmp => {
            if instrucao.modo == ModoEndereco::Indireto {
                Operacao::SaltarIndireto(instrucao.operando)
            } else {
                Operacao::Saltar(instrucao.operando)
            }
        }
        Jsr => Operacao::Chamar(instrucao.operando),
        Rts => Operacao::Retornar,
        Rti => Operacao::RetornarInterrupcao,
        Brk => Operacao::Interromper,
        Clc => Operacao::LimparCarry,
        Sec => Operacao::DefinirCarry,
        Cld => Operacao::LimparDecimal,
        Sed => Operacao::DefinirDecimal,
        Cli => Operacao::PermitirInterrupcoes,
        Sei => Operacao::InibirInterrupcoes,
        Clv => Operacao::LimparEstouro,
        Nop => Operacao::SemOperacao,
    };
    Ok(operacao)
}

/// Um nó da IR: uma instrução elevada, com endereço canônico, operação
/// semântica, efeito classificado e custo base de ciclos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSemantico {
    pub endereco: u16,
    pub operacao: Operacao,
    pub efeito: EfeitoClassificado,
    pub tamanho: u8,
    pub ciclos_base: u8,
    /// A tabela de opcodes cobra +1 ciclo se o endereçamento cruzar página
    /// (leituras indexadas; escritas e RMW já incluem o custo no base).
    pub ciclo_extra_pagina: bool,
}

impl NoSemantico {
    pub fn descrever(&self) -> String {
        format!(
            "${:04X}: {} ; efeito: {}",
            self.endereco,
            self.operacao.descrever(),
            self.efeito.descrever()
        )
    }

    /// Endereço da instrução seguinte em sequência (canônico).
    pub fn seguinte(&self) -> u16 {
        self.endereco.wrapping_add(self.tamanho as u16)
    }
}

/// Bloco básico: sequência sem desvio interno, com sucessores tipados
/// (endereços canônicos de início de bloco).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlocoSemantico {
    pub inicio: u16,
    pub nos: Vec<NoSemantico>,
    pub sucessores: Vec<(TipoAresta, u16)>,
}

/// Números da elevação, para o relatório de cobertura. Nada aqui é chute:
/// cada campo conta o que foi de fato elevado, executado ou ficou aberto.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelatorioCobertura {
    pub instrucoes_elevadas: usize,
    pub blocos: usize,
    pub bytes_codigo: usize,
    pub total_prg: usize,
    pub cobertura_prg_percentual: f64,
    /// Endereços distintos (canônicos) executados no trace fornecido.
    pub instrucoes_executadas_no_trace: usize,
    /// Desses, quantos estão elevados. Com trace, deve ser 100%.
    pub executadas_elevadas: usize,
    /// JMP indiretos que a análise estática não resolveu (ponteiro dinâmico).
    pub saltos_indiretos_estaticos_nao_resolvidos: usize,
    /// Alvos observados no trace por instrução de salto indireto
    /// (chave canônica; alvos como observados na execução).
    pub saltos_indiretos_resolvidos_por_trace: BTreeMap<u16, BTreeSet<u16>>,
    /// Alvos de controle (desvio/salto/chamada/sequência/indireto observado)
    /// fora da PRG ROM, contados por par (origem, alvo) distinto.
    pub alvos_fora_da_rom: usize,
    /// Inícios de instrução dentro dos bytes de outra instrução (truque de
    /// sobreposição) mais os conflitos que a descoberta estática já tinha
    /// apontado e não viraram nó.
    pub conflitos: usize,
    pub bytes_nao_codigo: usize,
}

impl RelatorioCobertura {
    pub fn resumo(&self) -> String {
        let percentual_executadas = if self.instrucoes_executadas_no_trace == 0 {
            100.0
        } else {
            self.executadas_elevadas as f64 * 100.0
                / self.instrucoes_executadas_no_trace as f64
        };
        format!(
            "cobertura: {} instrucoes elevadas em {} blocos; {} de {} bytes da PRG sao codigo ({:.2}%); \
             {} bytes nao-codigo; trace: {}/{} enderecos executados elevados ({:.1}%); \
             saltos indiretos nao resolvidos estaticamente: {} (resolvidos pelo trace: {} instrucao(oes)); \
             alvos fora da ROM: {}; conflitos de sobreposicao: {}",
            self.instrucoes_elevadas,
            self.blocos,
            self.bytes_codigo,
            self.total_prg,
            self.cobertura_prg_percentual,
            self.bytes_nao_codigo,
            self.executadas_elevadas,
            self.instrucoes_executadas_no_trace,
            percentual_executadas,
            self.saltos_indiretos_estaticos_nao_resolvidos,
            self.saltos_indiretos_resolvidos_por_trace.len(),
            self.alvos_fora_da_rom,
            self.conflitos,
        )
    }
}

/// O programa elevado: blocos, mapa endereço→(bloco, índice) e relatório.
#[derive(Clone, Debug)]
pub struct ProgramaElevado {
    pub blocos: Vec<BlocoSemantico>,
    pub mapa: BTreeMap<u16, (usize, usize)>,
    pub relatorio: RelatorioCobertura,
    /// PRG de 16 KiB: $8000-$BFFF é espelho de $C000-$FFFF e a consulta
    /// canoniza para a janela alta.
    pub prg_16k: bool,
}

impl ProgramaElevado {
    /// Canoniza um endereço de CPU para o endereço do nó, se houver espelho.
    pub fn canonizar(&self, endereco: u16) -> u16 {
        if self.prg_16k && endereco >= 0x8000 {
            endereco | 0x4000
        } else {
            endereco
        }
    }

    pub fn no_em(&self, endereco: u16) -> Option<&NoSemantico> {
        let (bloco, indice) = self.mapa.get(&self.canonizar(endereco))?;
        self.blocos.get(*bloco)?.nos.get(*indice)
    }
}

/// Alvo constante de `JMP (ponteiro)` com ponteiro na PRG, respeitando o bug
/// de página do 6502 (byte alto do início da mesma página). Mesmo critério
/// de `descobrir`; repetido aqui porque aquela função é privada.
fn alvo_indireto_constante(rom: &ines::Rom, ponteiro: u16) -> Option<u16> {
    if ponteiro < 0x8000 {
        return None;
    }
    let byte = |endereco: u16| {
        descobrir::local_de_endereco(rom, endereco)
            .map(|local| rom.prg[descobrir::deslocamento_prg(local)])
    };
    let baixo = byte(ponteiro)?;
    let endereco_alto = (ponteiro & 0xff00) | (ponteiro.wrapping_add(1) & 0x00ff);
    let alto = byte(endereco_alto)?;
    Some(u16::from_le_bytes([baixo, alto]))
}

/// Sucessores de controle de um nó, como (tipo, alvo de CPU sem canonizar).
/// `alvos_indiretos` são os alvos observados no trace para este nó.
fn sucessores_do_no(
    rom: &ines::Rom,
    no: &NoSemantico,
    alvos_indiretos: Option<&BTreeSet<u16>>,
) -> Vec<(TipoAresta, u16)> {
    let seguinte = no.seguinte();
    match no.operacao {
        Operacao::DesviarSe { destino, .. } => vec![
            (TipoAresta::DesvioTomado, destino),
            (TipoAresta::DesvioNaoTomado, seguinte),
        ],
        Operacao::Saltar(destino) => vec![(TipoAresta::Salto, destino)],
        Operacao::SaltarIndireto(ponteiro) => {
            if let Some(alvo) = alvo_indireto_constante(rom, ponteiro) {
                vec![(TipoAresta::Salto, alvo)]
            } else if let Some(alvos) = alvos_indiretos {
                alvos.iter().map(|alvo| (TipoAresta::Salto, *alvo)).collect()
            } else {
                Vec::new()
            }
        }
        Operacao::Chamar(destino) => vec![
            (TipoAresta::Chamada, destino),
            (TipoAresta::Sequencia, seguinte),
        ],
        Operacao::Retornar | Operacao::RetornarInterrupcao => Vec::new(),
        // BRK empilha PC+2: a continuação após o RTI é PC+2.
        Operacao::Interromper => {
            vec![(TipoAresta::Sequencia, no.endereco.wrapping_add(2))]
        }
        _ => vec![(TipoAresta::Sequencia, seguinte)],
    }
}

/// Eleva a ROM para a IR semântica: base estática de `descobrir` mais todos
/// os endereços executados do `trace` (quando fornecido).
///
/// Erro (nunca chute) quando: a ROM não é mapper 0 / PRG de 16 ou 32 KiB
/// (vindo de `descobrir`), ou o trace contém endereço executado fora da PRG
/// ROM ou que não decodifica como opcode oficial — nesse caso o programa
/// elevado estaria incompleto e o chamador precisa saber exatamente onde.
pub fn elevar(rom: &ines::Rom, trace: Option<&Trace>) -> Result<ProgramaElevado, String> {
    let descoberta = descobrir::descobrir(rom).map_err(|erro| erro.to_string())?;
    let prg_16k = rom.prg.len() == 16 * 1024;

    // Instruções por endereço canônico: primeiro a base estática.
    let mut instrucoes: BTreeMap<u16, Instrucao> = BTreeMap::new();
    for (local, instrucao) in &descoberta.instrucoes {
        instrucoes.insert(local.endereco, *instrucao);
    }
    let mut bytes_codigo: BTreeSet<usize> = descoberta.bytes_codigo.clone();

    // Depois, tudo que o trace executou. Canoniza o espelho NROM-16K do
    // mesmo jeito que `descobrir` (via `local_de_endereco`).
    let mut executados_canonicos: BTreeSet<u16> = BTreeSet::new();
    let mut saltos_resolvidos: BTreeMap<u16, BTreeSet<u16>> = BTreeMap::new();
    if let Some(trace) = trace {
        let mut problemas: Vec<String> = Vec::new();
        for &endereco in &trace.executados {
            match descobrir::instrucao_em(rom, endereco) {
                Ok((local, instrucao)) => {
                    executados_canonicos.insert(local.endereco);
                    instrucoes.entry(local.endereco).or_insert(instrucao);
                    for i in 0..instrucao.tamanho as u16 {
                        if let Some(parte) =
                            descobrir::local_de_endereco(rom, local.endereco.wrapping_add(i))
                        {
                            bytes_codigo.insert(descobrir::deslocamento_prg(parte));
                        }
                    }
                }
                Err(erro) => problemas.push(format!("${endereco:04X}: {erro}")),
            }
        }
        if !problemas.is_empty() {
            let total = problemas.len();
            problemas.truncate(16);
            return Err(format!(
                "trace contem {total} endereco(s) executado(s) que nao elevam \
                 (fora da PRG ROM ou opcode nao oficial); primeiros: {}",
                problemas.join("; ")
            ));
        }
        for (endereco, alvos) in &trace.saltos_indiretos {
            if let Some(local) = descobrir::local_de_endereco(rom, *endereco) {
                saltos_resolvidos
                    .entry(local.endereco)
                    .or_default()
                    .extend(alvos.iter().copied());
            }
        }
    }

    // Nós semânticos.
    let mut nos: BTreeMap<u16, NoSemantico> = BTreeMap::new();
    for (endereco, instrucao) in &instrucoes {
        nos.insert(
            *endereco,
            NoSemantico {
                endereco: *endereco,
                operacao: operacao_de(*endereco, instrucao)?,
                efeito: classificar_efeito(instrucao),
                tamanho: instrucao.tamanho,
                ciclos_base: instrucao.ciclos,
                ciclo_extra_pagina: instrucao.ciclo_extra_pagina,
            },
        );
    }

    // Líderes de bloco: entradas, funções, alvos de controle elevados,
    // alvos indiretos observados e a instrução após um terminador/chamada.
    let canonizar = |endereco: u16| -> Option<u16> {
        descobrir::local_de_endereco(rom, endereco).map(|local: Local| local.endereco)
    };
    let mut lideres: BTreeSet<u16> = BTreeSet::new();
    for (_, local) in &descoberta.entradas {
        lideres.insert(local.endereco);
    }
    for local in &descoberta.funcoes {
        lideres.insert(local.endereco);
    }
    let mut alvos_fora: BTreeSet<(u16, u16)> = BTreeSet::new();
    for no in nos.values() {
        let alvos = saltos_resolvidos.get(&no.endereco);
        for (tipo, alvo) in sucessores_do_no(rom, no, alvos) {
            match canonizar(alvo) {
                Some(canonico) => {
                    let abre_bloco = tipo != TipoAresta::Sequencia
                        || matches!(no.operacao, Operacao::Chamar(_));
                    if abre_bloco && nos.contains_key(&canonico) {
                        lideres.insert(canonico);
                    }
                }
                None => {
                    alvos_fora.insert((no.endereco, alvo));
                }
            }
        }
        if no.operacao.eh_terminadora() || matches!(no.operacao, Operacao::Chamar(_)) {
            // A continuação (PC+tamanho; PC+2 no BRK) abre bloco se elevada.
            let continuacao = if matches!(no.operacao, Operacao::Interromper) {
                no.endereco.wrapping_add(2)
            } else {
                no.seguinte()
            };
            if nos.contains_key(&continuacao) {
                lideres.insert(continuacao);
            }
        }
    }
    // Alvo indireto observado fora da ROM também é alvo fora declarado
    // (já entra pelo laço acima quando o nó do salto está elevado; aqui
    // cobre salto observado cujo nó, por algum motivo, não elevou).
    for (origem, alvos) in &saltos_resolvidos {
        for alvo in alvos {
            if canonizar(*alvo).is_none() {
                alvos_fora.insert((*origem, *alvo));
            }
        }
    }

    // Monta os blocos em ordem de endereço; lacuna ou líder abre bloco novo.
    let mut blocos: Vec<BlocoSemantico> = Vec::new();
    let mut mapa: BTreeMap<u16, (usize, usize)> = BTreeMap::new();
    let mut anterior: Option<NoSemantico> = None;
    for no in nos.values() {
        let contiguo = anterior.is_some_and(|anterior| anterior.seguinte() == no.endereco);
        if blocos.is_empty() || !contiguo || lideres.contains(&no.endereco) {
            blocos.push(BlocoSemantico {
                inicio: no.endereco,
                nos: Vec::new(),
                sucessores: Vec::new(),
            });
        }
        let indice_bloco = blocos.len() - 1;
        let indice_no = blocos[indice_bloco].nos.len();
        mapa.insert(no.endereco, (indice_bloco, indice_no));
        blocos[indice_bloco].nos.push(*no);
        anterior = Some(*no);
    }
    for bloco in &mut blocos {
        let ultimo = *bloco.nos.last().expect("bloco sempre tem ao menos um no");
        let alvos = saltos_resolvidos.get(&ultimo.endereco);
        let mut vistos: BTreeSet<(TipoAresta, u16)> = BTreeSet::new();
        for (tipo, alvo) in sucessores_do_no(rom, &ultimo, alvos) {
            if let Some(canonico) = canonizar(alvo) {
                if nos.contains_key(&canonico) && vistos.insert((tipo, canonico)) {
                    bloco.sucessores.push((tipo, canonico));
                }
            }
        }
    }

    // Conflitos: início dentro dos bytes de outra instrução elevada, mais os
    // que a descoberta apontou e não viraram nó (ex.: salto para o meio de
    // instrução que o trace nunca executou por ali).
    let mut conflitos: BTreeSet<u16> = BTreeSet::new();
    for no in nos.values() {
        for deslocamento in 1..no.tamanho as u16 {
            let dentro = no.endereco.wrapping_add(deslocamento);
            if nos.contains_key(&dentro) {
                conflitos.insert(dentro);
            }
        }
    }
    for local in &descoberta.conflitos_sobreposicao {
        conflitos.insert(local.endereco);
    }

    let executadas_elevadas = executados_canonicos
        .iter()
        .filter(|endereco| nos.contains_key(endereco))
        .count();
    let total_prg = rom.prg.len();
    let relatorio = RelatorioCobertura {
        instrucoes_elevadas: nos.len(),
        blocos: blocos.len(),
        bytes_codigo: bytes_codigo.len(),
        total_prg,
        cobertura_prg_percentual: if total_prg == 0 {
            0.0
        } else {
            bytes_codigo.len() as f64 * 100.0 / total_prg as f64
        },
        instrucoes_executadas_no_trace: executados_canonicos.len(),
        executadas_elevadas,
        saltos_indiretos_estaticos_nao_resolvidos: descoberta
            .saltos_indiretos_nao_resolvidos
            .len(),
        saltos_indiretos_resolvidos_por_trace: saltos_resolvidos,
        alvos_fora_da_rom: alvos_fora.len(),
        conflitos: conflitos.len(),
        bytes_nao_codigo: total_prg.saturating_sub(bytes_codigo.len()),
    };

    Ok(ProgramaElevado {
        blocos,
        mapa,
        relatorio,
        prg_16k,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rom_com_programa(prg: Vec<u8>) -> ines::Rom {
        let mut cabecalho = vec![0u8; 16];
        cabecalho[0..4].copy_from_slice(b"NES\x1a");
        cabecalho[4] = (prg.len() / (16 * 1024)) as u8;
        cabecalho[5] = 1; // CHR de 8 KiB
        let mut bytes = cabecalho;
        bytes.extend_from_slice(&prg);
        bytes.extend_from_slice(&vec![0u8; 8 * 1024]);
        ines::analisar(&bytes).unwrap()
    }

    fn por(prg: &mut [u8], endereco: u16, bytes: &[u8]) {
        let inicio = (endereco as usize) & 0x7fff;
        prg[inicio..inicio + bytes.len()].copy_from_slice(bytes);
    }

    fn vetores(prg: &mut [u8], nmi: u16, reset: u16, irq: u16) {
        let base = prg.len() - 6;
        prg[base..base + 2].copy_from_slice(&nmi.to_le_bytes());
        prg[base + 2..base + 4].copy_from_slice(&reset.to_le_bytes());
        prg[base + 4..base + 6].copy_from_slice(&irq.to_le_bytes());
    }

    /// Programa de brinquedo:
    /// $C000 SEI; LDA #$1E; STA $2001; LDA $2002; JSR $C020;
    ///       LDA #$02; STA $4014; JMP ($0010)
    /// $C020 INC $10; RTS
    /// $C030 RTI (NMI/IRQ)
    fn rom_brinquedo() -> ines::Rom {
        let mut prg = vec![0u8; 32 * 1024];
        por(
            &mut prg,
            0xc000,
            &[
                0x78, // SEI
                0xa9, 0x1e, // LDA #$1E
                0x8d, 0x01, 0x20, // STA $2001
                0xad, 0x02, 0x20, // LDA $2002
                0x20, 0x20, 0xc0, // JSR $C020
                0xa9, 0x02, // LDA #$02
                0x8d, 0x14, 0x40, // STA $4014
                0x6c, 0x10, 0x00, // JMP ($0010)
            ],
        );
        por(&mut prg, 0xc020, &[0xe6, 0x10, 0x60]); // INC $10; RTS
        por(&mut prg, 0xc030, &[0x40]); // RTI
        vetores(&mut prg, 0xc030, 0xc000, 0xc030);
        rom_com_programa(prg)
    }

    #[test]
    fn eleva_blocos_e_classifica_efeitos() {
        let programa = elevar(&rom_brinquedo(), None).unwrap();

        // Efeito classificado da escrita em $2001.
        let escrita_mascara = programa.no_em(0xc003).expect("STA $2001 elevado");
        assert_eq!(
            escrita_mascara.operacao,
            Operacao::Armazenar(Registrador::A, Destino::Absoluto(0x2001))
        );
        assert_eq!(escrita_mascara.efeito, EfeitoClassificado::DefinirMascaraPpu);

        // Leitura de $2002 e DMA de OAM classificados pelo domínio.
        assert_eq!(
            programa.no_em(0xc006).unwrap().efeito,
            EfeitoClassificado::LerEstadoPpu
        );
        assert_eq!(
            programa.no_em(0xc00e).unwrap().efeito,
            EfeitoClassificado::TransferirOam
        );
        // Carregar imediato e INC na página zero não têm efeito.
        assert_eq!(
            programa.no_em(0xc001).unwrap().efeito,
            EfeitoClassificado::Nenhum
        );
        assert_eq!(
            programa.no_em(0xc020).unwrap().efeito,
            EfeitoClassificado::Nenhum
        );

        // Blocos: entrada, continuação após JSR, sub-rotina e RTI.
        let inicios: Vec<u16> = programa.blocos.iter().map(|bloco| bloco.inicio).collect();
        assert_eq!(inicios, vec![0xc000, 0xc00c, 0xc020, 0xc030]);
        // Sucessores do primeiro bloco: chamada + sequência.
        assert_eq!(
            programa.blocos[0].sucessores,
            vec![
                (TipoAresta::Chamada, 0xc020),
                (TipoAresta::Sequencia, 0xc00c)
            ]
        );

        // Salto indireto dinâmico aparece no relatório, sem alvo inventado.
        assert_eq!(programa.relatorio.saltos_indiretos_estaticos_nao_resolvidos, 1);
        assert!(programa
            .relatorio
            .saltos_indiretos_resolvidos_por_trace
            .is_empty());
        assert_eq!(programa.relatorio.instrucoes_elevadas, 11);
        assert!(programa.relatorio.resumo().contains("11 instrucoes elevadas"));
    }

    #[test]
    fn descrever_e_legivel_em_pt_br() {
        let programa = elevar(&rom_brinquedo(), None).unwrap();
        let texto = programa.no_em(0xc001).unwrap().descrever();
        assert_eq!(texto, "$C001: carregar A de #$1E ; efeito: nenhum");
        let texto = programa.no_em(0xc003).unwrap().descrever();
        assert!(texto.contains("armazenar A em $2001"), "{texto}");
        assert!(texto.contains("máscara da PPU"), "{texto}");
    }

    #[test]
    fn trace_resolve_salto_indireto_e_cobre_executados() {
        let rom = rom_brinquedo();
        let mut trace = Trace::default();
        // Executou o caminho principal e o salto indireto caiu em $C020.
        for endereco in [0xc000, 0xc001, 0xc003, 0xc006, 0xc009, 0xc020, 0xc022] {
            trace.executados.insert(endereco);
        }
        trace
            .saltos_indiretos
            .entry(0xc011)
            .or_default()
            .insert(0xc020);

        let programa = elevar(&rom, Some(&trace)).unwrap();
        assert_eq!(programa.relatorio.instrucoes_executadas_no_trace, 7);
        assert_eq!(programa.relatorio.executadas_elevadas, 7);
        assert_eq!(
            programa
                .relatorio
                .saltos_indiretos_resolvidos_por_trace
                .get(&0xc011),
            Some(&BTreeSet::from([0xc020]))
        );
        // O bloco que termina no JMP indireto ganha o sucessor observado.
        let bloco = programa
            .blocos
            .iter()
            .find(|bloco| bloco.inicio == 0xc00c)
            .unwrap();
        assert_eq!(bloco.sucessores, vec![(TipoAresta::Salto, 0xc020)]);
    }

    #[test]
    fn trace_fora_da_rom_e_erro_declarado() {
        let rom = rom_brinquedo();
        let mut trace = Trace::default();
        trace.executados.insert(0x0200); // RAM: código fora da PRG
        let erro = elevar(&rom, Some(&trace)).unwrap_err();
        assert!(erro.contains("$0200"), "{erro}");
    }

    #[test]
    fn espelho_nrom_16k_canoniza_no_e_trace() {
        let mut prg = vec![0u8; 16 * 1024];
        // $C000 (e espelho $8000): LDA $54; JMP $C002
        prg[0] = 0xa5;
        prg[1] = 0x54;
        prg[2] = 0x4c;
        prg[3] = 0x02;
        prg[4] = 0xc0;
        vetores(&mut prg, 0x8000, 0x8000, 0x8000);
        let rom = rom_com_programa(prg);

        let mut trace = Trace::default();
        trace.executados.insert(0x8000); // executado pela janela espelhada
        trace.executados.insert(0xc002);
        let programa = elevar(&rom, Some(&trace)).unwrap();

        assert!(programa.prg_16k);
        // Consulta pelas duas janelas acha o mesmo nó canônico.
        assert_eq!(
            programa.no_em(0x8000).unwrap().endereco,
            programa.no_em(0xc000).unwrap().endereco
        );
        assert_eq!(
            programa.no_em(0xc000).unwrap().descrever(),
            "$C000: carregar A de $54 ; efeito: nenhum"
        );
        assert_eq!(programa.relatorio.executadas_elevadas, 2);
        assert_eq!(programa.relatorio.instrucoes_executadas_no_trace, 2);
    }

    #[test]
    fn classificacao_dinamica_respeita_faixa_alcancavel() {
        let instrucao = |bytes: &[u8]| mos6502::decodificar(bytes).unwrap();
        // LDA $C000,X nunca alcança registrador: nenhum efeito.
        assert_eq!(
            classificar_efeito(&instrucao(&[0xbd, 0x00, 0xc0])),
            EfeitoClassificado::Nenhum
        );
        // LDA $1F80,X pode cair em $2002: dinâmico.
        assert_eq!(
            classificar_efeito(&instrucao(&[0xbd, 0x80, 0x1f])),
            EfeitoClassificado::AcessoDinamico
        );
        // LDA ($10),Y pode apontar para qualquer lugar: dinâmico.
        assert_eq!(
            classificar_efeito(&instrucao(&[0xb1, 0x10])),
            EfeitoClassificado::AcessoDinamico
        );
        // Espelho da PPU: STA $2009 é $2001.
        assert_eq!(
            classificar_efeito(&instrucao(&[0x8d, 0x09, 0x20])),
            EfeitoClassificado::DefinirMascaraPpu
        );
        // Joypad e APU.
        assert_eq!(
            classificar_efeito(&instrucao(&[0xad, 0x16, 0x40])),
            EfeitoClassificado::LerJoypad(0)
        );
        assert_eq!(
            classificar_efeito(&instrucao(&[0xad, 0x17, 0x40])),
            EfeitoClassificado::LerJoypad(1)
        );
        assert_eq!(
            classificar_efeito(&instrucao(&[0x8d, 0x15, 0x40])),
            EfeitoClassificado::EscritaApu(0x4015)
        );
        assert_eq!(
            classificar_efeito(&instrucao(&[0xad, 0x15, 0x40])),
            EfeitoClassificado::LerEstadoApu
        );
    }
}
