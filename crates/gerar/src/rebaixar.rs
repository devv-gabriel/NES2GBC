// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Rebaixador da IR semântica para SM83 nativo (etapa 3).
//!
//! Diferenças para a tradução opcode a opcode da 0.5.5 (`traduzir.rs`,
//! que continua existindo como caminho antigo):
//!
//! - A entrada é a IR semântica elevada (`semantica::ir_semantica`):
//!   blocos básicos com operação e **efeito classificado**. A seleção de
//!   código é por padrão semântico/efeito, não por opcode cru.
//! - **Alocação de registradores por bloco**: o estado do 6502 mora nos
//!   registradores do SM83 durante todo o bloco (B=A, C=X, D=Y, E=P;
//!   S na HRAM), como na 0.5.4, e as **flags N/Z são preguiçosas dentro
//!   do bloco**: o produtor (registrador residente ou constante) fica
//!   anotado e N/Z só materializam em E uma vez, na saída do bloco ou
//!   antes de quem lê P (PHP, chamada, retorno, fronteira de NMI). Se a
//!   análise prova que N/Z são sobrescritas antes de qualquer leitura e
//!   de qualquer fronteira, não materializam nunca. Carry e overflow
//!   materializam sempre (são lidos por ADC/SBC/ROL/ROR seguintes).
//! - **Shims gerados específicos por efeito daquele jogo**: para cada
//!   efeito estático presente no programa (máscara/controle da PPU,
//!   rolagem, endereço/dado de VRAM, OAM, DMA, cada registrador da APU
//!   usado, joypad), gera-se uma rotina própria no banco 0 que chama
//!   direto o corpo de materialização provado da 0.5.5. Não há
//!   interpretação de registrador da PPU/APU em tempo de execução no
//!   caminho principal; a rotina genérica de mapa de memória só atende
//!   acesso dinâmico (endereço calculado), como rede de segurança
//!   declarada e contada no relatório.
//! - **Fronteira de NMI só onde pode travar**: cabeças de laço (alvo de
//!   aresta para trás), JSR, RTS e JMP indireto. Desvio condicional
//!   comum não paga a checagem; laço de espera (flag do NMI, sprite 0)
//!   tem aresta para trás e continua entregando o NMI.
//!
//! A materialização (apresentação, som, faixa Window do HUD/logo, corte
//! de sprites 64→40, paletas, montador, layout de bancos) é a provada
//! da 0.5.5, reaproveitada de propósito: o que muda é de onde vem o
//! código do jogo.

use std::collections::{BTreeMap, BTreeSet};

use semantica::ir_semantica::{
    AlvoDeslocamento, BlocoSemantico, Condicao, Destino, EfeitoClassificado, Fonte, NoSemantico,
    Operacao, ProgramaElevado, Registrador,
};
use semantica::maquina_gbc;
use semantica::Trace;

use crate::estado::*;
use crate::montador::*;
use crate::runtime::{montar_runtime, ConfigRuntime};
use crate::{espelhamento_efetivo, vetor, Erro, ResultadoGeracao, LOGO_NINTENDO};

// Registradores residentes do estado 6502 no SM83 (alocação do bloco).
const REG_A6502: u8 = REG_B;
const REG_X6502: u8 = REG_C;
const REG_Y6502: u8 = REG_D;
const REG_P6502: u8 = REG_E;

const FLAG_C: u8 = 0x01;
const FLAG_Z: u8 = 0x02;
const FLAG_I: u8 = 0x04;
const FLAG_D: u8 = 0x08;
const FLAG_V: u8 = 0x40;
const FLAG_N: u8 = 0x80;
const FLAGS_NZ: u8 = FLAG_N | FLAG_Z;
const FLAGS_TODAS: u8 = 0xff;

fn registrador_sm83(registrador: Registrador) -> u8 {
    match registrador {
        Registrador::A => REG_A6502,
        Registrador::X => REG_X6502,
        Registrador::Y => REG_Y6502,
    }
}

/// (define, usa) de flags por operação semântica.
fn define_usa(operacao: Operacao) -> (u8, u8) {
    use Operacao::*;
    match operacao {
        Carregar(..) | Transferir { .. } | TransferirDaPilha | DesempilharA
        | IncrementarMemoria(_) | DecrementarMemoria(_)
        | IncrementarRegistrador(_) | DecrementarRegistrador(_)
        | ELogico(_) | OuLogico(_) | OuExclusivo(_) => (FLAGS_NZ, 0),
        SomarComCarry(_) | SubtrairComCarry(_) => (FLAGS_NZ | FLAG_V | FLAG_C, FLAG_C),
        Comparar(..) => (FLAGS_NZ | FLAG_C, 0),
        TestarBits(_) => (FLAGS_NZ | FLAG_V, 0),
        DeslocarEsquerda(_) | DeslocarDireita(_) => (FLAGS_NZ | FLAG_C, 0),
        RotacionarEsquerda(_) | RotacionarDireita(_) => (FLAGS_NZ | FLAG_C, FLAG_C),
        EmpilharStatus => (0, FLAGS_TODAS),
        DesempilharStatus | RetornarInterrupcao => (FLAGS_TODAS, 0),
        DesviarSe { condicao, .. } => (
            0,
            match condicao {
                Condicao::CarryLimpo | Condicao::CarryDefinido => FLAG_C,
                Condicao::Igual | Condicao::Diferente => FLAG_Z,
                Condicao::Negativo | Condicao::PositivoOuZero => FLAG_N,
                Condicao::EstouroLimpo | Condicao::EstouroDefinido => FLAG_V,
            },
        ),
        // Barreira: o outro lado pode ler qualquer flag (PHP na rotina
        // chamada, P empilhado pelo NMI) e devolver qualquer estado.
        Chamar(_) | Retornar | SaltarIndireto(_) | Interromper => (FLAGS_TODAS, FLAGS_TODAS),
        LimparCarry | DefinirCarry => (FLAG_C, 0),
        LimparDecimal | DefinirDecimal => (FLAG_D, 0),
        PermitirInterrupcoes | InibirInterrupcoes => (FLAG_I, 0),
        LimparEstouro => (FLAG_V, 0),
        Armazenar(..) | TransferirParaPilha | EmpilharA | Saltar(_) | SemOperacao => (0, 0),
    }
}

/// Produtor preguiçoso de N/Z dentro do bloco.
#[derive(Clone, Copy)]
enum ProdutorNz {
    Registrador(u8),
    Constante(u8),
}

#[derive(Default)]
struct EstadoBloco {
    nz_preguicoso: Option<ProdutorNz>,
    /// HL conhecido (endereco estatico ja carregado neste bloco).
    /// So vale dentro do bloco e e invalidado por qualquer emissao
    /// que possa destruir HL (ver `preserva_hl` em emitir_no).
    hl: Option<u16>,
}

/// Driver de som com tick desacoplado da lógica (etapa 5), quando a
/// análise prova o padrão inteiro. Endereços do driver classificado
/// do Antarctic Adventure; a detecção (`detectar_audio_desacoplado`)
/// só liga se cada condição se verificar na IR, senão o tick segue
/// por quadro de lógica como no original.
#[derive(Clone, Copy)]
struct AudioDesacoplado {
    /// Entrada do tick do driver ($FB5C).
    tick: u16,
    /// Único JSR para o tick, dentro do NMI ($F320): suprimido.
    chamador: u16,
    /// RTS final do tick ($FB74): remendado para `fim_tick_audio`.
    fim: u16,
    /// Único leitor externo do estado do driver ($E233, LDA $32).
    leitor: u16,
    /// Página zero do contador de duração do triângulo ($32).
    contador_triangulo: u8,
}

struct Contexto {
    /// Endereço canônico do NES -> (banco MBC5, endereço GBC).
    mapa: BTreeMap<u16, (u8, u16)>,
    banco_atual: u8,
    runtime: BTreeMap<String, u16>,
    shims: BTreeMap<String, u16>,
    vetor_irq: u16,
    banco_prg0: u8,
    banco_prg1: u8,
    rom_em_wram: bool,
    prg_16k: bool,
    audio: Option<AudioDesacoplado>,
}

impl Contexto {
    fn rotina(&self, nome: &str) -> u16 {
        *self
            .runtime
            .get(nome)
            .unwrap_or_else(|| panic!("rotina do runtime ausente: {nome}"))
    }

    fn shim(&self, nome: &str) -> u16 {
        *self
            .shims
            .get(nome)
            .unwrap_or_else(|| panic!("shim nao gerado: {nome}"))
    }

    fn canonizar(&self, endereco: u16) -> u16 {
        if self.prg_16k && endereco >= 0x8000 {
            endereco | 0x4000
        } else {
            endereco
        }
    }

    fn destino(&self, endereco_nes: u16) -> Option<(u8, u16)> {
        self.mapa.get(&self.canonizar(endereco_nes)).copied()
    }
}

/// Análise prévia por nó (índice global na ordem dos blocos ordenados).
struct Analise {
    /// N/Z definidas aqui são sobrescritas antes de leitura/fronteira.
    nz_mortas: Vec<bool>,
    /// Todas as flags definidas aqui estão mortas (idem).
    todas_mortas: Vec<bool>,
    /// Bloco é cabeça de laço (fronteira de NMI na entrada).
    cabeca_de_laco: BTreeSet<u16>,
}

fn analisar(blocos: &[BlocoSemantico], vetor_nmi: u16) -> Analise {
    // Cabeças de laço: alvo de desvio/salto vindo de endereço >= alvo.
    let mut cabeca_de_laco = BTreeSet::new();
    for bloco in blocos {
        for no in &bloco.nos {
            let alvo = match no.operacao {
                Operacao::DesviarSe { destino, .. } => Some(destino),
                Operacao::Saltar(destino) => Some(destino),
                _ => None,
            };
            if let Some(alvo) = alvo {
                if alvo <= no.endereco {
                    cabeca_de_laco.insert(alvo);
                }
            }
        }
    }
    // Dentro do manipulador de NMI não se entrega outro NMI; a
    // fronteira na cabeça dele só custaria ciclos.
    cabeca_de_laco.remove(&vetor_nmi);

    // Nós em ordem de endereço, com a marca de fronteira de cada um:
    // cabeça de laço ou barreira (JSR/RTS/JMP indireto/BRK) lê P antes
    // de executar, então a prova de flags mortas para antes dela.
    let mut nos: Vec<&NoSemantico> = blocos.iter().flat_map(|b| b.nos.iter()).collect();
    nos.sort_by_key(|no| no.endereco);
    let fronteira = |no: &NoSemantico| -> bool {
        cabeca_de_laco.contains(&no.endereco)
            || matches!(
                no.operacao,
                Operacao::Chamar(_)
                    | Operacao::Retornar
                    | Operacao::SaltarIndireto(_)
                    | Operacao::Interromper
            )
    };
    let mortas = |indice: usize, mascara: u8| -> bool {
        if mascara == 0 {
            return false;
        }
        let mut pendentes = mascara;
        let mut j = indice + 1;
        while j < nos.len()
            && nos[j - 1].seguinte() == nos[j].endereco
            && !fronteira(nos[j])
        {
            let (define, usa) = define_usa(nos[j].operacao);
            if usa & pendentes != 0 {
                return false;
            }
            pendentes &= !define;
            if pendentes == 0 {
                return true;
            }
            j += 1;
        }
        false
    };
    // Devolve na ordem dos blocos (não na ordem de endereço): monta o
    // mapa endereço -> (nz_mortas, todas_mortas) e relê por bloco.
    let mut por_endereco: BTreeMap<u16, (bool, bool)> = BTreeMap::new();
    for (indice, no) in nos.iter().enumerate() {
        let (define, _) = define_usa(no.operacao);
        por_endereco.insert(
            no.endereco,
            (
                mortas(indice, define & FLAGS_NZ),
                mortas(indice, define),
            ),
        );
    }
    let mut nz_mortas = Vec::new();
    let mut todas_mortas = Vec::new();
    for bloco in blocos {
        for no in &bloco.nos {
            let (nz, todas) = por_endereco[&no.endereco];
            nz_mortas.push(nz);
            todas_mortas.push(todas);
        }
    }
    Analise {
        nz_mortas,
        todas_mortas,
        cabeca_de_laco,
    }
}

/// Prova do desacoplamento do tick de áudio (etapa 5). O padrão
/// classificado, medido no oráculo e na IR do Antarctic Adventure:
/// o tick do driver ($FB5C) tem um único chamador em toda a IR (o
/// JSR $F320 dentro do NMI, incondicional, 1 tick por NMI), nenhum
/// salto/desvio aponta para a entrada ou para o RTS final ($FB74),
/// o comando do driver não tem cabeça de laço interna (instalação
/// atômica entre fronteiras) e a lógica lê o estado do driver num
/// único lugar ($E233, contador do triângulo). Se qualquer condição
/// falhar, devolve None e nada muda: sem prova, sem gambiarra.
fn detectar_audio_desacoplado(blocos: &[BlocoSemantico]) -> Option<AudioDesacoplado> {
    let audio = AudioDesacoplado {
        tick: 0xfb5c,
        chamador: 0xf320,
        fim: 0xfb74,
        leitor: 0xe233,
        contador_triangulo: 0x32,
    };
    let mut chamadores = Vec::new();
    let mut tem_tick = false;
    let mut tem_fim = false;
    let mut tem_leitor = false;
    for bloco in blocos {
        for no in &bloco.nos {
            match no.operacao {
                Operacao::Chamar(destino) if destino == audio.tick => {
                    chamadores.push(no.endereco)
                }
                Operacao::Chamar(destino) if destino == audio.fim => return None,
                Operacao::Saltar(destino) | Operacao::DesviarSe { destino, .. }
                    if destino == audio.tick || destino == audio.fim =>
                {
                    return None
                }
                _ => {}
            }
            if no.endereco == audio.tick {
                tem_tick = true;
            }
            if no.endereco == audio.fim && matches!(no.operacao, Operacao::Retornar) {
                tem_fim = true;
            }
            if no.endereco == audio.leitor
                && matches!(
                    no.operacao,
                    Operacao::Carregar(Registrador::A, Fonte::PaginaZero(0x32))
                )
            {
                tem_leitor = true;
            }
        }
    }
    if chamadores == [audio.chamador] && tem_tick && tem_fim && tem_leitor {
        Some(audio)
    } else {
        None
    }
}

// ---------------------------------------------------------------------
// Shims gerados específicos por efeito
// ---------------------------------------------------------------------

/// Corpo de um shim gerado. ABI: escrita recebe o valor em A; leitura
/// devolve o valor em A. Preserva BC/DE (estado residente); destrói
/// HL e as flags do SM83.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CorpoShim {
    /// Chama o corpo de escrita da PPU indicado (TEMP1 = valor).
    EscritaPpu(&'static str),
    /// Chama o corpo de leitura da PPU indicado (retorna A).
    LeituraPpu(&'static str),
    /// Escrita em registrador da APU: sombra + aplicar_apu.
    EscritaApu(u16),
    /// Leitura do $4015.
    LerEstadoApu,
    /// DMA de OAM ($4014): TEMP1 = página.
    TransferirOam,
    /// Latch do joypad ($4016 escrita).
    EscritaJoypad,
    /// Leitura do joypad porta 0.
    LerJoypad0,
    /// Leitura do joypad porta 1 (sem botões: $40, declarado).
    LerJoypad1,
}

/// Nome do shim de escrita para um efeito estático, se houver.
fn shim_escrita(efeito: EfeitoClassificado, endereco: u16) -> Option<(String, CorpoShim)> {
    use EfeitoClassificado::*;
    let (nome, corpo) = match efeito {
        DefinirControlePpu => ("definir_controle_ppu", CorpoShim::EscritaPpu("escrever_ppu_ctrl")),
        DefinirMascaraPpu => ("definir_mascara_ppu", CorpoShim::EscritaPpu("escrever_ppu_mascara")),
        DefinirRolagem => ("definir_rolagem", CorpoShim::EscritaPpu("escrever_ppu_rolagem")),
        DefinirEnderecoVram => (
            "definir_endereco_vram",
            CorpoShim::EscritaPpu("escrever_ppu_endereco"),
        ),
        AcessarVram => ("escrever_vram", CorpoShim::EscritaPpu("escrever_ppu_dados")),
        AcessarOam => {
            if endereco & 7 == 3 {
                (
                    "definir_endereco_oam",
                    CorpoShim::EscritaPpu("escrever_ppu_oam_endereco"),
                )
            } else {
                ("escrever_oam", CorpoShim::EscritaPpu("escrever_ppu_oam_dados"))
            }
        }
        EscritaApu(registrador) => {
            return Some((
                format!("escrever_apu_{registrador:04x}"),
                CorpoShim::EscritaApu(registrador),
            ))
        }
        TransferirOam => ("transferir_oam", CorpoShim::TransferirOam),
        EscritaJoypad => ("escrever_joypad", CorpoShim::EscritaJoypad),
        _ => return None,
    };
    Some((nome.to_string(), corpo))
}

/// Nome do shim de leitura para um efeito estático, se houver.
fn shim_leitura(efeito: EfeitoClassificado) -> Option<(String, CorpoShim)> {
    use EfeitoClassificado::*;
    let (nome, corpo) = match efeito {
        LerEstadoPpu => ("ler_estado_ppu", CorpoShim::LeituraPpu("ler_ppu_estado")),
        AcessarOam => ("ler_oam", CorpoShim::LeituraPpu("ler_ppu_oam")),
        AcessarVram => ("ler_vram", CorpoShim::LeituraPpu("ler_ppu_dados")),
        LerEstadoApu => ("ler_estado_apu", CorpoShim::LerEstadoApu),
        LerJoypad(0) => ("ler_joypad_0", CorpoShim::LerJoypad0),
        LerJoypad(_) => ("ler_joypad_1", CorpoShim::LerJoypad1),
        _ => return None,
    };
    Some((nome.to_string(), corpo))
}

/// Coleta os shims que este programa de fato usa (efeitos estáticos
/// presentes nos nós), na ordem determinística do nome.
fn coletar_shims(programa: &ProgramaElevado) -> BTreeMap<String, CorpoShim> {
    let mut shims = BTreeMap::new();
    for bloco in &programa.blocos {
        for no in &bloco.nos {
            // O lado do acesso sai da operação: armazenar/RMW escreve;
            // carregar/ALU/comparar/testar lê. RMW em registrador de
            // dispositivo lê e escreve (dois shims).
            let (le, escreve) = match no.operacao {
                Operacao::Armazenar(..) => (false, true),
                Operacao::IncrementarMemoria(_)
                | Operacao::DecrementarMemoria(_)
                | Operacao::DeslocarEsquerda(AlvoDeslocamento::Memoria(_))
                | Operacao::DeslocarDireita(AlvoDeslocamento::Memoria(_))
                | Operacao::RotacionarEsquerda(AlvoDeslocamento::Memoria(_))
                | Operacao::RotacionarDireita(AlvoDeslocamento::Memoria(_)) => (true, true),
                _ => (true, false),
            };
            let endereco = match no.operacao {
                Operacao::Armazenar(_, destino) => destino.endereco_estatico(),
                Operacao::Carregar(_, fonte)
                | Operacao::SomarComCarry(fonte)
                | Operacao::SubtrairComCarry(fonte)
                | Operacao::ELogico(fonte)
                | Operacao::OuLogico(fonte)
                | Operacao::OuExclusivo(fonte)
                | Operacao::Comparar(_, fonte)
                | Operacao::TestarBits(fonte) => fonte.endereco_estatico(),
                Operacao::IncrementarMemoria(destino)
                | Operacao::DecrementarMemoria(destino) => destino.endereco_estatico(),
                _ => None,
            }
            .unwrap_or(0);
            if escreve {
                if let Some((nome, corpo)) = shim_escrita(no.efeito, endereco) {
                    shims.insert(nome, corpo);
                }
            }
            if le {
                if let Some((nome, corpo)) = shim_leitura(no.efeito) {
                    shims.insert(nome, corpo);
                }
            }
        }
    }
    shims
}

/// Emite os shims gerados a partir de `base` (banco 0, depois do
/// runtime). Devolve os bytes e o mapa nome -> endereço.
fn gerar_shims(
    shims: &BTreeMap<String, CorpoShim>,
    runtime: &BTreeMap<String, u16>,
    base: u16,
) -> Result<(Vec<u8>, BTreeMap<String, u16>), Erro> {
    let mut m = Montador::novo(base);
    let rotina = |nome: &str| -> u16 {
        *runtime
            .get(nome)
            .unwrap_or_else(|| panic!("rotina do runtime ausente: {nome}"))
    };
    for (nome, corpo) in shims {
        m.rotulo(nome);
        match corpo {
            CorpoShim::EscritaPpu(corpo_nome) => {
                m.push_bc();
                m.push_de();
                m.ld_mem_a(TEMP1);
                m.call(rotina(corpo_nome));
                m.pop_de();
                m.pop_bc();
                m.ret();
            }
            CorpoShim::LeituraPpu(corpo_nome) => {
                m.push_bc();
                m.push_de();
                m.call(rotina(corpo_nome));
                m.pop_de();
                m.pop_bc();
                m.ret();
            }
            CorpoShim::EscritaApu(registrador) => {
                m.push_bc();
                m.push_de();
                m.ld_mem_a(TEMP1);
                if *registrador == 0x4015 {
                    m.ld_mem_a(APU_ESTADO);
                }
                // Sombra $4000-$401F; L = offset, como aplicar_apu pede.
                m.ld_hl_imm(REGISTROS_APU | (registrador & 0x1f));
                m.ld_r_r(REG_HL, REG_A);
                m.call(rotina("aplicar_apu"));
                m.pop_de();
                m.pop_bc();
                m.ret();
            }
            CorpoShim::LerEstadoApu => {
                m.ld_a_mem(APU_ESTADO);
                m.and_imm(0x1f);
                m.ret();
            }
            CorpoShim::TransferirOam => {
                m.push_bc();
                m.push_de();
                m.ld_mem_a(TEMP1);
                m.call(rotina("escrever_dma_oam"));
                m.pop_de();
                m.pop_bc();
                m.ret();
            }
            CorpoShim::EscritaJoypad => {
                m.push_bc();
                m.push_de();
                m.ld_mem_a(TEMP1);
                m.call(rotina("escrever_joypad"));
                m.pop_de();
                m.pop_bc();
                m.ret();
            }
            CorpoShim::LerJoypad0 => {
                m.push_bc();
                m.push_de();
                m.call(rotina("ler_joypad"));
                m.pop_de();
                m.pop_bc();
                m.ret();
            }
            CorpoShim::LerJoypad1 => {
                // Joypad 2 sem botões: bit 0 sempre 0, $40 do
                // barramento. O shift da porta 1 não é modelado
                // (declarado no relatório da etapa).
                m.ld_r_imm(REG_A, 0x40);
                m.ret();
            }
        }
    }
    m.finalizar().map_err(Erro::Montagem)
}

// ---------------------------------------------------------------------
// Acesso a memória e flags
// ---------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Enderecamento {
    PaginaZero(u8),
    PaginaZeroX(u8),
    PaginaZeroY(u8),
    Absoluto(u16),
    AbsolutoX(u16),
    AbsolutoY(u16),
    IndiretoX(u8),
    IndiretoY(u8),
}

impl From<Fonte> for Enderecamento {
    fn from(fonte: Fonte) -> Self {
        match fonte {
            Fonte::PaginaZero(e) => Self::PaginaZero(e),
            Fonte::PaginaZeroX(e) => Self::PaginaZeroX(e),
            Fonte::PaginaZeroY(e) => Self::PaginaZeroY(e),
            Fonte::Absoluto(e) => Self::Absoluto(e),
            Fonte::AbsolutoX(e) => Self::AbsolutoX(e),
            Fonte::AbsolutoY(e) => Self::AbsolutoY(e),
            Fonte::IndiretoX(e) => Self::IndiretoX(e),
            Fonte::IndiretoY(e) => Self::IndiretoY(e),
            Fonte::Imediato(_) | Fonte::Acumulador => {
                panic!("fonte sem enderecamento de memoria")
            }
        }
    }
}

impl From<Destino> for Enderecamento {
    fn from(destino: Destino) -> Self {
        match destino {
            Destino::PaginaZero(e) => Self::PaginaZero(e),
            Destino::PaginaZeroX(e) => Self::PaginaZeroX(e),
            Destino::PaginaZeroY(e) => Self::PaginaZeroY(e),
            Destino::Absoluto(e) => Self::Absoluto(e),
            Destino::AbsolutoX(e) => Self::AbsolutoX(e),
            Destino::AbsolutoY(e) => Self::AbsolutoY(e),
            Destino::IndiretoX(e) => Self::IndiretoX(e),
            Destino::IndiretoY(e) => Self::IndiretoY(e),
        }
    }
}

#[derive(Clone, PartialEq)]
enum Acesso {
    /// HL já é o endereço no GBC (RAM $C000, SRAM $A000).
    Direto,
    /// ROM: banco WRAM (PRG 16 KiB) ou banco MBC5 da PRG.
    Rom(u8),
    /// Shim gerado específico do efeito.
    Shim(String),
    /// Leitura de registrador só-escrita: 0 (como a 0.5.5; o oráculo
    /// devolve barramento aberto — divergência declarada).
    Zero,
    /// Escrita sem efeito (ROM mapper 0, $2002).
    Ignorar,
    /// Endereço calculado: atalhos inline + rotina genérica de mapa.
    Generico,
    /// Escrita indexada na APU ($4000,X/$4000,Y, o driver de som):
    /// offset < $14 vai direto para sombra + aplicar_apu, sem passar
    /// pela rede generica; $14+ (DMA/$4015/joypad/frame) cai nela.
    ApuIndexado,
}

fn banco_rom(ctx: &Contexto, base: u16) -> u8 {
    if ctx.rom_em_wram {
        let trecho = ((base & 0x3fff) >> 12) as u8;
        if trecho == 0 {
            1
        } else {
            4 + trecho
        }
    } else if base < 0xc000 {
        ctx.banco_prg0
    } else {
        ctx.banco_prg1
    }
}

fn acesso_indexado(ctx: &Contexto, base: u16) -> Acesso {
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

fn acesso_leitura(ctx: &Contexto, fonte: Fonte, efeito: EfeitoClassificado) -> Acesso {
    match fonte {
        Fonte::PaginaZero(_) | Fonte::PaginaZeroX(_) | Fonte::PaginaZeroY(_) => Acesso::Direto,
        Fonte::Absoluto(endereco) => {
            if let Some((nome, _)) = shim_leitura(efeito) {
                Acesso::Shim(nome)
            } else if endereco < 0x2000 || (0x6000..0x8000).contains(&endereco) {
                Acesso::Direto
            } else if endereco >= 0x8000 {
                Acesso::Rom(banco_rom(ctx, endereco))
            } else if endereco < 0x4020 {
                Acesso::Zero
            } else {
                Acesso::Generico
            }
        }
        Fonte::AbsolutoX(base) | Fonte::AbsolutoY(base) => acesso_indexado(ctx, base),
        Fonte::IndiretoX(_) | Fonte::IndiretoY(_) => Acesso::Generico,
        Fonte::Imediato(_) | Fonte::Acumulador => panic!("fonte sem acesso de memoria"),
    }
}

fn acesso_escrita(ctx: &Contexto, destino: Destino, efeito: EfeitoClassificado) -> Acesso {
    match destino {
        Destino::PaginaZero(_) | Destino::PaginaZeroX(_) | Destino::PaginaZeroY(_) => {
            Acesso::Direto
        }
        Destino::Absoluto(endereco) => {
            if let Some((nome, _)) = shim_escrita(efeito, endereco) {
                Acesso::Shim(nome)
            } else if endereco < 0x2000 || (0x6000..0x8000).contains(&endereco) {
                Acesso::Direto
            } else if endereco >= 0x8000 || endereco < 0x4020 {
                Acesso::Ignorar
            } else {
                Acesso::Generico
            }
        }
        Destino::AbsolutoX(base) | Destino::AbsolutoY(base) => {
            if base == 0x4000 {
                Acesso::ApuIndexado
            } else {
                match acesso_indexado(ctx, base) {
                    Acesso::Rom(_) => Acesso::Ignorar,
                    outro => outro,
                }
            }
        }
        Destino::IndiretoX(_) | Destino::IndiretoY(_) => Acesso::Generico,
    }
}

fn base_mapeada(ctx: &Contexto, enderecamento: Enderecamento, acesso: &Acesso) -> u16 {
    let base = match enderecamento {
        Enderecamento::Absoluto(e)
        | Enderecamento::AbsolutoX(e)
        | Enderecamento::AbsolutoY(e) => e,
        _ => 0,
    };
    match acesso {
        Acesso::Direto => {
            if base < 0x2000 {
                RAM_NES | (base & 0x07ff)
            } else {
                0xa000 | (base & 0x1fff)
            }
        }
        Acesso::Rom(_) if ctx.rom_em_wram => 0xd000 | (base & 0x0fff),
        Acesso::Rom(_) => 0x4000 | (base & 0x3fff),
        _ => base,
    }
}

fn somar_a_em_hl(m: &mut Montador) {
    let sem_carry = m.rotulo_local("soma_hl_sem_carry");
    m.add_a_r(REG_L);
    m.ld_r_r(REG_L, REG_A);
    m.jr_cond_rotulo(COND_NC, &sem_carry);
    m.inc_r(REG_H);
    m.rotulo(&sem_carry);
}

fn carregar_hl_estatico(m: &mut Montador, estado: &mut EstadoBloco, endereco: u16) {
    match estado.hl {
        Some(atual) if atual == endereco => {}
        Some(atual) if atual >> 8 == endereco >> 8 => {
            m.ld_r_imm(REG_L, endereco as u8);
        }
        _ => m.ld_hl_imm(endereco),
    }
    estado.hl = Some(endereco);
}

/// HL = endereço efetivo (mapeado quando direto/ROM; espaço do NES
/// quando genérico). Destrói A. Endereço estático já em HL (cache do
/// bloco) não recarrega; mesmo byte alto só troca o baixo.
fn endereco_efetivo(
    m: &mut Montador,
    ctx: &Contexto,
    estado: &mut EstadoBloco,
    enderecamento: Enderecamento,
    acesso: &Acesso,
) {
    match enderecamento {
        Enderecamento::PaginaZero(e) => {
            carregar_hl_estatico(m, estado, RAM_NES | e as u16)
        }
        Enderecamento::PaginaZeroX(e) => {
            estado.hl = None;
            m.ld_r_r(REG_A, REG_X6502);
            m.add_a_imm(e);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
        }
        Enderecamento::PaginaZeroY(e) => {
            estado.hl = None;
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_imm(e);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
        }
        Enderecamento::Absoluto(_) => {
            carregar_hl_estatico(m, estado, base_mapeada(ctx, enderecamento, acesso))
        }
        Enderecamento::AbsolutoX(_) => {
            estado.hl = None;
            m.ld_hl_imm(base_mapeada(ctx, enderecamento, acesso));
            m.ld_r_r(REG_A, REG_X6502);
            somar_a_em_hl(m);
        }
        Enderecamento::AbsolutoY(_) => {
            estado.hl = None;
            m.ld_hl_imm(base_mapeada(ctx, enderecamento, acesso));
            m.ld_r_r(REG_A, REG_Y6502);
            somar_a_em_hl(m);
        }
        Enderecamento::IndiretoX(e) => {
            estado.hl = None;
            m.ld_r_r(REG_A, REG_X6502);
            m.add_a_imm(e);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
            m.ld_r_r(REG_A, REG_HL);
            m.inc_r(REG_L);
            m.ld_r_r(REG_H, REG_HL);
            m.ld_r_r(REG_L, REG_A);
        }
        Enderecamento::IndiretoY(e) => {
            estado.hl = None;
            m.ld_r_imm(REG_L, e);
            m.ld_r_imm(REG_H, (RAM_NES >> 8) as u8);
            m.ld_r_r(REG_A, REG_HL);
            m.inc_r(REG_L);
            m.ld_r_r(REG_H, REG_HL);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_r(REG_A, REG_Y6502);
            somar_a_em_hl(m);
        }
    }
}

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

/// A = byte do acesso (HL já calculado quando aplicável). Preserva
/// BC/DE; HL só quando `preservar_hl` e o acesso é direto/genérico.
fn ler_efetivo(m: &mut Montador, ctx: &Contexto, estado: &mut EstadoBloco, acesso: &Acesso, preservar_hl: bool) {
    if !matches!(acesso, Acesso::Direto) && !preservar_hl {
        estado.hl = None;
    }
    match acesso {
        Acesso::Direto => m.ld_r_r(REG_A, REG_HL),
        Acesso::Zero => m.xor_r(REG_A),
        Acesso::Shim(nome) => {
            if preservar_hl {
                m.push_hl();
            }
            m.call(ctx.shim(nome));
            if preservar_hl {
                m.pop_hl();
            }
        }
        Acesso::Rom(banco) if ctx.rom_em_wram => ler_rom_wram(m, *banco),
        Acesso::Rom(banco) => {
            m.ld_r_imm(REG_A, *banco);
            m.call(ctx.rotina("ler_rom_direto"));
        }
        Acesso::Ignorar => m.xor_r(REG_A),
        // ApuIndexado so existe na escrita; leitura cai no generico.
        Acesso::Generico | Acesso::ApuIndexado => ler_generico(m, ctx, preservar_hl),
    }
}

/// Leitura de endereço calculado: atalhos inline RAM/SRAM/ROM; só
/// PPU/APU/expansão vai para a rotina genérica de mapa.
fn ler_generico(m: &mut Montador, ctx: &Contexto, preservar_hl: bool) {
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
    m.call(ctx.rotina("ler_rom_direto"));
    if preservar_hl {
        m.pop_hl();
    }
    m.jr_rotulo(&rotulo_fim);
    m.rotulo(&rotulo_sram);
    if preservar_hl {
        m.push_hl();
    }
    m.add_a_imm(0x40);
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
    m.call(ctx.rotina("ler_memoria"));
    m.rotulo(&rotulo_fim);
}

/// Grava A no acesso (HL já calculado quando aplicável). A volta com o
/// valor gravado; BC/DE preservados. Com `preservar_flags`, as flags
/// do SM83 sobrevivem (shifts guardam o carry nelas).
fn escrever_efetivo(
    m: &mut Montador,
    ctx: &Contexto,
    estado: &mut EstadoBloco,
    acesso: &Acesso,
    preservar_flags: bool,
) {
    if !matches!(acesso, Acesso::Direto | Acesso::Ignorar | Acesso::Zero | Acesso::Rom(_)) {
        estado.hl = None;
    }
    match acesso {
        Acesso::Direto => m.ld_r_r(REG_HL, REG_A),
        Acesso::Ignorar | Acesso::Zero | Acesso::Rom(_) => {}
        Acesso::Shim(nome) => {
            if preservar_flags {
                m.push_af();
                m.call(ctx.shim(nome));
                m.pop_af();
            } else {
                m.call(ctx.shim(nome));
                // Todo shim de escrita guarda o valor em TEMP1.
                m.ld_a_mem(TEMP1);
            }
        }
        Acesso::ApuIndexado => {
            // HL = $4000+indice (H=$40 sempre: indice <= $FF nao
            // cruza a pagina), A = valor. Offset < $14: sombra +
            // aplicar_apu direto (L = offset, como a rotina pede).
            // $14+ tem semantica propria (DMA, $4015, joypad, frame
            // counter): rede generica, com HL intacto.
            let generico = m.rotulo_local("apu_indexado_generico");
            let fim = m.rotulo_local("apu_indexado_fim");
            m.ld_mem_a(TEMP1);
            m.ld_r_r(REG_A, REG_L);
            m.cp_imm(0x14);
            m.jr_cond_rotulo(COND_NC, &generico);
            m.push_bc();
            m.push_de();
            m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
            m.ld_a_mem(TEMP1);
            m.ld_r_r(REG_HL, REG_A);
            m.call(ctx.rotina("aplicar_apu"));
            m.pop_de();
            m.pop_bc();
            m.jr_rotulo(&fim);
            m.rotulo(&generico);
            m.ld_a_mem(TEMP1);
            m.call(ctx.rotina("escrever_memoria"));
            m.rotulo(&fim);
            m.ld_a_mem(TEMP1);
        }
        Acesso::Generico if preservar_flags => m.call(ctx.rotina("escrever_memoria")),
        Acesso::Generico => {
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
            m.call(ctx.rotina("escrever_memoria"));
            m.rotulo(&rotulo_fim);
            m.ld_a_mem(TEMP1);
        }
    }
}

/// A = valor da fonte. HL = endereço efetivo nos modos de memória.
fn carregar_valor(m: &mut Montador, ctx: &Contexto, estado: &mut EstadoBloco, fonte: Fonte, efeito: EfeitoClassificado) {
    match fonte {
        Fonte::Imediato(valor) => m.ld_r_imm(REG_A, valor),
        Fonte::Acumulador => m.ld_r_r(REG_A, REG_A6502),
        _ => {
            let acesso = acesso_leitura(ctx, fonte, efeito);
            if !matches!(acesso, Acesso::Shim(_) | Acesso::Zero) {
                endereco_efetivo(m, ctx, estado, fonte.into(), &acesso);
            }
            ler_efetivo(m, ctx, estado, &acesso, false);
        }
    }
}

/// Funde em E os bits de flag que estão em L, limpando `mascara`.
fn fundir_flags_de_l(m: &mut Montador, mascara: u8) {
    m.ld_r_r(REG_A, REG_P6502);
    m.and_imm(!mascara);
    m.or_r(REG_L);
    m.ld_r_r(REG_P6502, REG_A);
}

/// Materializa N/Z preguiçosas em E (uma vez, na saída do bloco ou
/// antes de quem lê P). Destrói A/HL.
fn materializar_nz(m: &mut Montador, ctx: &Contexto, estado: &mut EstadoBloco) {
    match estado.nz_preguicoso.take() {
        None => {}
        Some(ProdutorNz::Constante(valor)) => {
            if valor & 0x80 != 0 {
                m.set_r(7, REG_P6502);
            } else {
                m.res_r(7, REG_P6502);
            }
            if valor == 0 {
                m.set_r(1, REG_P6502);
            } else {
                m.res_r(1, REG_P6502);
            }
        }
        Some(ProdutorNz::Registrador(registrador)) => {
            estado.hl = None;
            let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
            m.ld_r_r(REG_L, registrador);
            m.ld_r_imm(REG_H, alto);
            m.ld_r_r(REG_A, REG_HL);
            m.ld_r_r(REG_L, REG_A);
            fundir_flags_de_l(m, FLAGS_NZ);
        }
    }
}

/// Anota o produtor de N/Z, ou descarta se mortas com prova.
fn definir_nz(estado: &mut EstadoBloco, produtor: ProdutorNz, mortas: bool) {
    estado.nz_preguicoso = if mortas { None } else { Some(produtor) };
}

/// N/Z/C em E a partir do resultado em A com carry do SM83 ainda
/// válido (CMP/shifts). `carry_invertido`: carry do SM83 é empréstimo.
fn materializar_nzc_de_a(m: &mut Montador, ctx: &Contexto, mascara: u8, carry_invertido: bool) {
    let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, alto);
    m.ld_r_r(REG_A, REG_HL);
    let sem_carry = m.rotulo_local("nzc_sem_carry");
    m.jr_cond_rotulo(
        if carry_invertido { COND_C } else { COND_NC },
        &sem_carry,
    );
    m.or_imm(FLAG_C);
    m.rotulo(&sem_carry);
    m.ld_r_r(REG_L, REG_A);
    fundir_flags_de_l(m, mascara);
}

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

fn desempilhar_a_inline(m: &mut Montador) {
    m.ld_a_mem(ESTADO_S);
    m.inc_r(REG_A);
    m.ld_mem_a(ESTADO_S);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0xc1);
    m.ld_r_r(REG_A, REG_HL);
}

/// Salta para o destino rebaixado; desconhecido vai pelo despachante
/// (que para de forma visível se o endereço não foi elevado).
fn saltar_para(m: &mut Montador, ctx: &Contexto, endereco_nes: u16) {
    match ctx.destino(endereco_nes) {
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

/// Fronteira de NMI: só chama a rotina se houver VBlank pendente e
/// fora do manipulador. E já está exato aqui (materializado antes, ou
/// cabeça de bloco). Retorno do RTI é para `endereco_no`.
///
/// Com o tick de áudio desacoplado (etapa 5), a mesma fronteira
/// entrega ticks pendentes do driver — inclusive dentro do
/// manipulador de NMI, onde a lógica roda — antes de entregar o
/// NMI. É fronteira de instrução válida com E exato, nunca meio de
/// opcode/shim/comando; a guarda do bit7 impede reentrada
/// pelas cabeças de laço dentro do próprio tick. O tick volta para
/// esta fronteira pelo despachante e só então o NMI é entregue.
fn fronteira_nmi(m: &mut Montador, ctx: &Contexto, endereco_no: u16) {
    // Uma leitura HRAM decide tudo: bits0-5 NMIs pendentes, bit7
    // tick de audio devido, bit6 dentro do tick. Nada pendente =
    // mesmo custo da fronteira da etapa 4.
    let fim = m.rotulo_local("sem_nmi");
    let sem_tick = m.rotulo_local("sem_tick_audio");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, &fim);
    if ctx.audio.is_some() {
        // Dentro do tick nao se entrega tick nem NMI: o manipulador
        // rodando a logica no meio do driver rasgaria o estado dos
        // canais (comando instalado com o tick pela metade).
        m.bit_r(6, REG_A);
        m.jr_cond_rotulo(COND_NZ, &fim);
        m.bit_r(7, REG_A);
        m.jr_cond_rotulo(COND_Z, &sem_tick);
        m.ld_hl_imm(endereco_no);
        m.jp(ctx.rotina("entregar_tick_audio"));
        m.rotulo(&sem_tick);
    }
    m.ld_a_mem(EM_NMI);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_NZ, &fim);
    m.ld_hl_imm(endereco_no);
    m.call(ctx.rotina("verificar_interrupcao"));
    m.rotulo(&fim);
}

// ---------------------------------------------------------------------
// Emissão por nó e por bloco
// ---------------------------------------------------------------------

struct NoCtx<'a> {
    ctx: &'a Contexto,
    nz_mortas: bool,
    todas_mortas: bool,
    cair_para_seguinte: bool,
}

/// Operando rápido: imediato ou direto em HL. Err = caminho geral.
fn operando_rapido(
    m: &mut Montador,
    ctx: &Contexto,
    estado: &mut EstadoBloco,
    fonte: Fonte,
    efeito: EfeitoClassificado,
) -> Result<Option<u8>, ()> {
    match fonte {
        Fonte::Imediato(valor) => Ok(Some(valor)),
        _ if matches!(acesso_leitura(ctx, fonte, efeito), Acesso::Direto) => {
            endereco_efetivo(m, ctx, estado, fonte.into(), &Acesso::Direto);
            Ok(None)
        }
        _ => Err(()),
    }
}

/// Funde o carry do SM83 (ainda válido) no bit C de E.
/// `invertido`: carry do SM83 é empréstimo (SBC).
fn fundir_carry(m: &mut Montador, invertido: bool) {
    let sem_carry = m.rotulo_local("fundir_sem_carry");
    let fim = m.rotulo_local("fundir_carry_fim");
    m.jr_cond_rotulo(if invertido { COND_C } else { COND_NC }, &sem_carry);
    m.ld_r_r(REG_A, REG_P6502);
    m.or_imm(FLAG_C);
    m.jr_rotulo(&fim);
    m.rotulo(&sem_carry);
    m.ld_r_r(REG_A, REG_P6502);
    m.and_imm(!FLAG_C);
    m.rotulo(&fim);
    m.ld_r_r(REG_P6502, REG_A);
}

/// Emite um nó. Devolve o endereço GBC que o mapa/despachante deve
/// usar para este nó: normalmente o início da emissão; em JSR/RTS/JMP
/// indireto, o ponto depois de materializar N/Z (o retorno do RTI
/// reexecuta a fronteira, mas não pode rematerializar N/Z de um
/// registrador que o manipulador já pode ter destruído — E já está
/// exato). O fluxo sequencial passa pela materialização normalmente.
/// A emissao deste no preserva HL (ou o deixa num endereco estatico
/// conhecido, registrado em estado.hl)? Lista conservadora: o que
/// nao esta aqui invalida o cache de HL no fim do no. Os acessos
/// nao-diretos ja invalidam dentro de ler/escrever_efetivo.
fn preserva_hl(no_ctx: &NoCtx, no: &NoSemantico) -> bool {
    use Operacao::*;
    match no.operacao {
        Carregar(..) | Armazenar(..) | Transferir { .. } | TransferirParaPilha
        | TransferirDaPilha | ELogico(_) | OuLogico(_) | OuExclusivo(_)
        | Comparar(..) | IncrementarRegistrador(_) | DecrementarRegistrador(_)
        | LimparCarry | DefinirCarry | LimparDecimal | DefinirDecimal
        | PermitirInterrupcoes | InibirInterrupcoes | LimparEstouro
        | SemOperacao => true,
        IncrementarMemoria(destino) | DecrementarMemoria(destino) => {
            no_ctx.nz_mortas
                && acesso_escrita(no_ctx.ctx, destino, no.efeito) == Acesso::Direto
        }
        _ => false,
    }
}

fn emitir_no(
    m: &mut Montador,
    no_ctx: &NoCtx,
    no: &NoSemantico,
    estado: &mut EstadoBloco,
) -> u16 {
    let endereco = emitir_no_interno(m, no_ctx, no, estado);
    if !preserva_hl(no_ctx, no) {
        estado.hl = None;
    }
    endereco
}

fn emitir_no_interno(
    m: &mut Montador,
    no_ctx: &NoCtx,
    no: &NoSemantico,
    estado: &mut EstadoBloco,
) -> u16 {
    let ctx = no_ctx.ctx;
    let inicio = m.aqui();
    let mut endereco_mapa = inicio;
    match no.operacao {
        // Leitor externo do driver (etapa 5): LDA $32 vira
        // ler-e-limpar o latch "contador chegou a 1", sem perder o
        // valor atual se ele ainda for 1. Equivalente observavel ao
        // original, onde o tick rodava antes da logica no mesmo NMI
        // e o ==1 era sempre amostrado.
        Operacao::Carregar(Registrador::A, Fonte::PaginaZero(0x32))
            if ctx.audio.is_some_and(|audio| audio.leitor == no.endereco) =>
        {
            let sem_latch = m.rotulo_local("leitor_sem_latch");
            let pronto = m.rotulo_local("leitor_pronto");
            m.ld_a_mem(RAM_NES + 0x32);
            m.ld_r_r(REG_A6502, REG_A);
            m.ld_a_mem(LATCH_TRIANGULO);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_Z, &sem_latch);
            m.xor_r(REG_A);
            m.ld_mem_a(LATCH_TRIANGULO);
            m.ld_r_imm(REG_A6502, 1);
            m.jr_rotulo(&pronto);
            m.rotulo(&sem_latch);
            m.rotulo(&pronto);
            definir_nz(
                estado,
                ProdutorNz::Registrador(REG_A6502),
                no_ctx.nz_mortas,
            );
        }
        Operacao::Carregar(registrador, fonte) => {
            let destino = registrador_sm83(registrador);
            match fonte {
                Fonte::Imediato(valor) => {
                    m.ld_r_imm(destino, valor);
                    definir_nz(estado, ProdutorNz::Constante(valor), no_ctx.nz_mortas);
                }
                _ if matches!(acesso_leitura(ctx, fonte, no.efeito), Acesso::Direto) => {
                    endereco_efetivo(m, ctx, estado, fonte.into(), &Acesso::Direto);
                    m.ld_r_r(destino, REG_HL);
                    definir_nz(estado, ProdutorNz::Registrador(destino), no_ctx.nz_mortas);
                }
                _ => {
                    carregar_valor(m, ctx, estado, fonte, no.efeito);
                    m.ld_r_r(destino, REG_A);
                    definir_nz(estado, ProdutorNz::Registrador(destino), no_ctx.nz_mortas);
                }
            }
        }
        Operacao::Armazenar(registrador, destino) => {
            let acesso = acesso_escrita(ctx, destino, no.efeito);
            if acesso == Acesso::Direto {
                endereco_efetivo(m, ctx, estado, destino.into(), &acesso);
                m.ld_r_r(REG_HL, registrador_sm83(registrador));
            } else if acesso != Acesso::Ignorar {
                if !matches!(acesso, Acesso::Shim(_)) {
                    endereco_efetivo(m, ctx, estado, destino.into(), &acesso);
                }
                m.ld_r_r(REG_A, registrador_sm83(registrador));
                escrever_efetivo(m, ctx, estado, &acesso, false);
            }
        }
        Operacao::Transferir { de, para } => {
            m.ld_r_r(registrador_sm83(para), registrador_sm83(de));
            definir_nz(
                estado,
                ProdutorNz::Registrador(registrador_sm83(para)),
                no_ctx.nz_mortas,
            );
        }
        Operacao::TransferirParaPilha => {
            m.ld_r_r(REG_A, REG_X6502);
            m.ld_mem_a(ESTADO_S);
        }
        Operacao::TransferirDaPilha => {
            m.ld_a_mem(ESTADO_S);
            m.ld_r_r(REG_X6502, REG_A);
            definir_nz(estado, ProdutorNz::Registrador(REG_X6502), no_ctx.nz_mortas);
        }
        Operacao::SomarComCarry(fonte) | Operacao::SubtrairComCarry(fonte) => {
            let eh_sbc = matches!(no.operacao, Operacao::SubtrairComCarry(_));
            if no_ctx.todas_mortas {
                // Só o resultado importa (prova na análise).
                match operando_rapido(m, ctx, estado, fonte, no.efeito) {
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
                        carregar_valor(m, ctx, estado, fonte, no.efeito);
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
                estado.nz_preguicoso = None;
            } else {
                let imediato = match operando_rapido(m, ctx, estado, fonte, no.efeito) {
                    Ok(Some(imediato)) => Some(imediato),
                    Ok(None) => {
                        m.ld_r_r(REG_A, REG_HL);
                        m.ld_mem_a(TEMP0);
                        None
                    }
                    Err(()) => {
                        carregar_valor(m, ctx, estado, fonte, no.efeito);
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
                fundir_carry(m, eh_sbc);
                // Overflow: ADC ((antigo^res)&(operando^res)) /
                // SBC ((antigo^res)&(antigo^operando)), bit 7.
                m.ld_a_mem(TEMP2);
                m.xor_r(REG_A6502);
                m.ld_mem_a(TEMP3);
                match imediato {
                    Some(imediato) => {
                        m.ld_a_mem(if eh_sbc { TEMP2 } else { TEMP1 });
                        m.xor_imm(imediato);
                    }
                    None => {
                        m.ld_a_mem(if eh_sbc { TEMP2 } else { TEMP1 });
                        m.ld_hl_imm(TEMP0);
                        m.xor_r(REG_HL);
                    }
                }
                m.ld_hl_imm(TEMP3);
                m.and_r(REG_HL);
                m.and_imm(0x80);
                m.res_r(6, REG_P6502);
                let sem_overflow = m.rotulo_local("sem_overflow");
                m.jr_cond_rotulo(COND_Z, &sem_overflow);
                m.set_r(6, REG_P6502);
                m.rotulo(&sem_overflow);
                definir_nz(estado, ProdutorNz::Registrador(REG_A6502), no_ctx.nz_mortas);
            }
        }
        Operacao::ELogico(fonte) | Operacao::OuLogico(fonte) | Operacao::OuExclusivo(fonte) => {
            let aplicar = |m: &mut Montador, imediato: Option<u8>| {
                m.ld_r_r(REG_A, REG_A6502);
                match (no.operacao, imediato) {
                    (Operacao::ELogico(_), Some(v)) => m.and_imm(v),
                    (Operacao::OuLogico(_), Some(v)) => m.or_imm(v),
                    (Operacao::OuExclusivo(_), Some(v)) => m.xor_imm(v),
                    (Operacao::ELogico(_), None) => m.and_r(REG_HL),
                    (Operacao::OuLogico(_), None) => m.or_r(REG_HL),
                    _ => m.xor_r(REG_HL),
                }
            };
            match operando_rapido(m, ctx, estado, fonte, no.efeito) {
                Ok(imediato) => aplicar(m, imediato),
                Err(()) => {
                    carregar_valor(m, ctx, estado, fonte, no.efeito);
                    m.ld_mem_a(TEMP0);
                    m.ld_hl_imm(TEMP0);
                    aplicar(m, None);
                }
            }
            m.ld_r_r(REG_A6502, REG_A);
            if matches!(no.operacao, Operacao::ELogico(Fonte::Imediato(0))) {
                definir_nz(estado, ProdutorNz::Constante(0), no_ctx.nz_mortas);
            } else {
                definir_nz(estado, ProdutorNz::Registrador(REG_A6502), no_ctx.nz_mortas);
            }
        }
        Operacao::Comparar(registrador, fonte) => {
            let sem_efeito = matches!(fonte, Fonte::Imediato(_))
                || matches!(acesso_leitura(ctx, fonte, no.efeito), Acesso::Direto);
            if !(no_ctx.todas_mortas && sem_efeito) {
                match operando_rapido(m, ctx, estado, fonte, no.efeito) {
                    Ok(Some(imediato)) => {
                        m.ld_r_r(REG_A, registrador_sm83(registrador));
                        m.sub_imm(imediato);
                    }
                    Ok(None) => {
                        m.ld_r_r(REG_A, registrador_sm83(registrador));
                        m.sub_r(REG_HL);
                    }
                    Err(()) => {
                        carregar_valor(m, ctx, estado, fonte, no.efeito);
                        m.ld_mem_a(TEMP0);
                        m.ld_hl_imm(TEMP0);
                        m.ld_r_r(REG_A, registrador_sm83(registrador));
                        m.sub_r(REG_HL);
                    }
                }
                if !no_ctx.todas_mortas {
                    materializar_nzc_de_a(m, ctx, FLAGS_NZ | FLAG_C, true);
                }
            }
            estado.nz_preguicoso = None;
        }
        Operacao::TestarBits(fonte) => {
            let sem_efeito =
                matches!(acesso_leitura(ctx, fonte, no.efeito), Acesso::Direto);
            if !(no_ctx.todas_mortas && sem_efeito) {
                carregar_valor(m, ctx, estado, fonte, no.efeito);
                m.ld_mem_a(TEMP0);
                if !no_ctx.todas_mortas {
                    m.ld_hl_imm(TEMP0);
                    m.ld_r_r(REG_A, REG_A6502);
                    m.and_r(REG_HL);
                    m.ld_r_imm(REG_L, 0);
                    let sem_z = m.rotulo_local("bit_sem_z");
                    m.jr_cond_rotulo(COND_NZ, &sem_z);
                    m.set_r(1, REG_L);
                    m.rotulo(&sem_z);
                    m.ld_a_mem(TEMP0);
                    m.and_imm(0xc0);
                    m.or_r(REG_L);
                    m.ld_r_r(REG_L, REG_A);
                    fundir_flags_de_l(m, FLAGS_NZ | FLAG_V);
                }
            }
            estado.nz_preguicoso = None;
        }
        Operacao::DeslocarEsquerda(alvo)
        | Operacao::DeslocarDireita(alvo)
        | Operacao::RotacionarEsquerda(alvo)
        | Operacao::RotacionarDireita(alvo) => {
            let rotacao = matches!(
                no.operacao,
                Operacao::RotacionarEsquerda(_) | Operacao::RotacionarDireita(_)
            );
            // Memoria direta: desloca/rotaciona em (HL), sem passar
            // o valor por A/TEMP2 (o carry do SM83 sai da operacao
            // e o LD seguinte nao mexe nas flags).
            if let AlvoDeslocamento::Memoria(destino) = alvo {
                if acesso_escrita(ctx, destino, no.efeito) == Acesso::Direto {
                    endereco_efetivo(m, ctx, estado, destino.into(), &Acesso::Direto);
                    if rotacao {
                        m.ld_r_r(REG_A, REG_P6502);
                        m.rrca();
                    }
                    match no.operacao {
                        Operacao::DeslocarEsquerda(_) => m.sla_r(REG_HL),
                        Operacao::DeslocarDireita(_) => m.srl_r(REG_HL),
                        Operacao::RotacionarEsquerda(_) => m.rl_r(REG_HL),
                        _ => m.rr_r(REG_HL),
                    }
                    if !no_ctx.todas_mortas {
                        m.ld_r_r(REG_A, REG_HL);
                        materializar_nzc_de_a(m, ctx, FLAGS_NZ | FLAG_C, false);
                    }
                    estado.nz_preguicoso = None;
                    return inicio;
                }
            }
            let acesso = match alvo {
                AlvoDeslocamento::Acumulador => {
                    m.ld_r_r(REG_A, REG_A6502);
                    None
                }
                AlvoDeslocamento::Memoria(destino) => {
                    let acesso = acesso_escrita(ctx, destino, no.efeito);
                    if !matches!(acesso, Acesso::Shim(_)) {
                        endereco_efetivo(m, ctx, estado, destino.into(), &acesso);
                    }
                    // Leitura do mesmo endereço (RMW): o acesso de
                    // leitura pode ser shim próprio ($2007 etc.).
                    let acesso_leitura = acesso_leitura(ctx, destino.como_fonte(), no.efeito);
                    ler_efetivo(m, ctx, estado, &acesso_leitura, true);
                    Some(acesso)
                }
            };
            if rotacao {
                m.ld_mem_a(TEMP2);
                m.ld_r_r(REG_A, REG_P6502);
                m.rrca();
                m.ld_a_mem(TEMP2);
            }
            match no.operacao {
                Operacao::DeslocarEsquerda(_) => m.sla_r(REG_A),
                Operacao::DeslocarDireita(_) => m.srl_r(REG_A),
                Operacao::RotacionarEsquerda(_) => m.rl_r(REG_A),
                _ => m.rr_r(REG_A),
            }
            match acesso {
                None => {
                    m.ld_r_r(REG_A6502, REG_A);
                    if !no_ctx.todas_mortas {
                        fundir_carry(m, false);
                    }
                    definir_nz(estado, ProdutorNz::Registrador(REG_A6502), no_ctx.nz_mortas);
                }
                Some(acesso) => {
                    escrever_efetivo(m, ctx, estado, &acesso, true);
                    if !no_ctx.todas_mortas {
                        materializar_nzc_de_a(m, ctx, FLAGS_NZ | FLAG_C, false);
                    }
                    estado.nz_preguicoso = None;
                }
            }
        }
        Operacao::IncrementarMemoria(destino) | Operacao::DecrementarMemoria(destino) => {
            let acesso = acesso_escrita(ctx, destino, no.efeito);
            if acesso == Acesso::Direto {
                endereco_efetivo(m, ctx, estado, destino.into(), &Acesso::Direto);
                if matches!(no.operacao, Operacao::IncrementarMemoria(_)) {
                    m.inc_r(REG_HL);
                } else {
                    m.dec_r(REG_HL);
                }
                if !no_ctx.nz_mortas {
                    m.ld_r_r(REG_A, REG_HL);
                    let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
                    m.ld_r_r(REG_L, REG_A);
                    m.ld_r_imm(REG_H, alto);
                    m.ld_r_r(REG_A, REG_HL);
                    m.ld_r_r(REG_L, REG_A);
                    fundir_flags_de_l(m, FLAGS_NZ);
                }
                estado.nz_preguicoso = None;
                return inicio;
            }
            if !matches!(acesso, Acesso::Shim(_)) {
                endereco_efetivo(m, ctx, estado, destino.into(), &acesso);
            }
            let acesso_leitura = acesso_leitura(ctx, destino.como_fonte(), no.efeito);
            ler_efetivo(m, ctx, estado, &acesso_leitura, true);
            if matches!(no.operacao, Operacao::IncrementarMemoria(_)) {
                m.inc_r(REG_A);
            } else {
                m.dec_r(REG_A);
            }
            escrever_efetivo(m, ctx, estado, &acesso, false);
            if !no_ctx.nz_mortas {
                // Resultado em A (rascunho): materializa N/Z já.
                let alto = (ctx.rotina("tabela_nz") >> 8) as u8;
                m.ld_r_r(REG_L, REG_A);
                m.ld_r_imm(REG_H, alto);
                m.ld_r_r(REG_A, REG_HL);
                m.ld_r_r(REG_L, REG_A);
                fundir_flags_de_l(m, FLAGS_NZ);
            }
            estado.nz_preguicoso = None;
        }
        Operacao::IncrementarRegistrador(registrador)
        | Operacao::DecrementarRegistrador(registrador) => {
            let registrador = registrador_sm83(registrador);
            if matches!(no.operacao, Operacao::IncrementarRegistrador(_)) {
                m.inc_r(registrador);
            } else {
                m.dec_r(registrador);
            }
            definir_nz(estado, ProdutorNz::Registrador(registrador), no_ctx.nz_mortas);
        }
        Operacao::EmpilharA => {
            empilhar_inline(m, |m| m.ld_r_r(REG_A, REG_A6502));
        }
        Operacao::EmpilharStatus => {
            materializar_nz(m, ctx, estado);
            empilhar_inline(m, |m| {
                m.ld_r_r(REG_A, REG_P6502);
                m.or_imm(0x30);
            });
        }
        Operacao::DesempilharA => {
            desempilhar_a_inline(m);
            m.ld_r_r(REG_A6502, REG_A);
            definir_nz(estado, ProdutorNz::Registrador(REG_A6502), no_ctx.nz_mortas);
        }
        Operacao::DesempilharStatus => {
            desempilhar_a_inline(m);
            m.and_imm(0xef);
            m.or_imm(0x20);
            m.ld_r_r(REG_P6502, REG_A);
            estado.nz_preguicoso = None;
        }
        Operacao::DesviarSe { condicao, destino } => {
            materializar_nz(m, ctx, estado);
            let (bit, tomado_quando_um) = match condicao {
                Condicao::PositivoOuZero => (7, false),
                Condicao::Negativo => (7, true),
                Condicao::EstouroLimpo => (6, false),
                Condicao::EstouroDefinido => (6, true),
                Condicao::CarryLimpo => (0, false),
                Condicao::CarryDefinido => (0, true),
                Condicao::Diferente => (1, false),
                Condicao::Igual => (1, true),
            };
            m.bit_r(bit, REG_P6502);
            if no_ctx.cair_para_seguinte {
                let fim = m.rotulo_local("desvio_seguinte");
                m.jr_cond_rotulo(if tomado_quando_um { COND_Z } else { COND_NZ }, &fim);
                saltar_para(m, ctx, destino);
                m.rotulo(&fim);
            } else {
                let tomado = m.rotulo_local("desvio_tomado");
                m.jr_cond_rotulo(if tomado_quando_um { COND_NZ } else { COND_Z }, &tomado);
                saltar_para(m, ctx, no.seguinte());
                m.rotulo(&tomado);
                saltar_para(m, ctx, destino);
            }
        }
        Operacao::Saltar(destino) => {
            materializar_nz(m, ctx, estado);
            saltar_para(m, ctx, destino);
        }
        Operacao::SaltarIndireto(ponteiro) => {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            fronteira_nmi(m, ctx, no.endereco);
            m.ld_hl_imm(ponteiro);
            m.call(ctx.rotina("ler_memoria"));
            m.ld_mem_a(TEMP0);
            let alto = (ponteiro & 0xff00) | (ponteiro.wrapping_add(1) & 0x00ff);
            m.ld_hl_imm(alto);
            m.call(ctx.rotina("ler_memoria"));
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP0);
            m.ld_r_r(REG_L, REG_A);
            m.jp(ctx.rotina("despachar"));
        }
        // Chamada original do tick suprimida (etapa 5): o tick agora
        // e entregue na fronteira de cabeca de laco, na taxa da
        // tela. A deteccao provou chamador unico; o codigo do tick
        // continua emitido e alcancado pelo despachante.
        Operacao::Chamar(destino)
            if ctx
                .audio
                .is_some_and(|audio| audio.chamador == no.endereco && audio.tick == destino) =>
        {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
        }
        Operacao::Chamar(destino) => {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            // Sem fronteira de NMI aqui: todo ciclo do CFG passa
            // por uma cabeca de laco (alvo de aresta para tras), que
            // e onde o NMI e entregue; checar em todo JSR/RTS
            // custava 28 T por chamada sem mudar a semantica (a
            // interrupcao cai numa fronteira de instrucao valida,
            // com E exato). Laco por JMP indireto continua com
            // fronteira propria, abaixo.
            let retorno_menos_um = no.seguinte().wrapping_sub(1);
            // Empilha o par de uma vez: HL = $C100+S, grava alto,
            // baixo, S -= 2.
            m.ld_a_mem(ESTADO_S);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, 0xc1);
            m.ld_r_imm(REG_A, (retorno_menos_um >> 8) as u8);
            m.ld_r_r(REG_HL, REG_A);
            m.dec_r(REG_L);
            m.ld_r_imm(REG_A, retorno_menos_um as u8);
            m.ld_r_r(REG_HL, REG_A);
            m.dec_r(REG_L);
            m.ld_r_r(REG_A, REG_L);
            m.ld_mem_a(ESTADO_S);
            saltar_para(m, ctx, destino);
            estado.nz_preguicoso = None;
        }
        // RTS final do tick (etapa 5): nao ha retorno falso na pilha
        // emulada; volta pela rotina que restaura o estado salvo na
        // entrega e retorna a fronteira pelo despachante.
        Operacao::Retornar
            if ctx.audio.is_some_and(|audio| audio.fim == no.endereco) =>
        {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            m.jp(ctx.rotina("fim_tick_audio"));
        }
        Operacao::Retornar => {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            // Desempilha o par de uma vez: S += 2, HL = retorno+1.
            m.ld_a_mem(ESTADO_S);
            m.add_a_imm(2);
            m.ld_mem_a(ESTADO_S);
            m.dec_r(REG_A);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, 0xc1);
            m.ld_r_r(REG_A, REG_HL);
            m.ld_mem_a(TEMP0);
            m.inc_r(REG_L);
            m.ld_r_r(REG_A, REG_HL);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP0);
            m.ld_r_r(REG_L, REG_A);
            m.inc_hl();
            m.jp(ctx.rotina("despachar"));
        }
        Operacao::RetornarInterrupcao => {
            m.xor_r(REG_A);
            m.ld_mem_a(EM_NMI);
            let sem_fila = m.rotulo_local("rti_sem_fila");
            let fila_pronta = m.rotulo_local("rti_fila_pronta");
            m.ld_a_mem(NMI_FILA);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_Z, &sem_fila);
            m.ld_mem_a(TEMP2);
            m.xor_r(REG_A);
            m.ld_mem_a(NMI_FILA);
            // Transfere a fila preservando os bits do tick (6-7).
            m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
            m.ld_mem_a(TEMP3);
            m.and_imm(0x3f);
            m.ld_hl_imm(TEMP2);
            m.add_a_r(REG_HL);
            m.cp_imm(TETO_FILA_NMI + 1);
            m.jr_cond_rotulo(COND_C, &fila_pronta);
            m.ld_r_imm(REG_A, TETO_FILA_NMI);
            m.rotulo(&fila_pronta);
            m.ld_mem_a(TEMP2);
            m.ld_a_mem(TEMP3);
            m.and_imm(0xc0);
            m.ld_hl_imm(TEMP2);
            m.or_r(REG_HL);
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
            estado.nz_preguicoso = None;
        }
        Operacao::Interromper => {
            materializar_nz(m, ctx, estado);
            let retorno = no.endereco.wrapping_add(2);
            empilhar_inline(m, |m| m.ld_r_imm(REG_A, (retorno >> 8) as u8));
            empilhar_inline(m, |m| m.ld_r_imm(REG_A, retorno as u8));
            empilhar_inline(m, |m| {
                m.ld_r_r(REG_A, REG_P6502);
                m.or_imm(0x30);
            });
            m.set_r(2, REG_P6502);
            m.ld_hl_imm(ctx.vetor_irq);
            m.jp(ctx.rotina("despachar"));
        }
        Operacao::LimparCarry => m.res_r(0, REG_P6502),
        Operacao::DefinirCarry => m.set_r(0, REG_P6502),
        Operacao::LimparDecimal => m.res_r(3, REG_P6502),
        Operacao::DefinirDecimal => m.set_r(3, REG_P6502),
        Operacao::PermitirInterrupcoes => m.res_r(2, REG_P6502),
        Operacao::InibirInterrupcoes => m.set_r(2, REG_P6502),
        Operacao::LimparEstouro => m.res_r(6, REG_P6502),
        Operacao::SemOperacao => {}
    }
    endereco_mapa
}

/// Emite um bloco inteiro. Devolve os endereços GBC de mapa de cada nó
/// (na ordem dos nós), relativos ao `base` do montador.
fn emitir_bloco(
    m: &mut Montador,
    ctx: &Contexto,
    bloco: &BlocoSemantico,
    analise: &Analise,
    indice_global: usize,
    cair_para_seguinte: bool,
) -> Vec<u16> {
    let mut estado = EstadoBloco::default();
    // O mapa do primeiro nó aponta para a fronteira: o retorno do RTI
    // e os desvios para a cabeça do laço passam por ela.
    let inicio_bloco = m.aqui();
    if analise.cabeca_de_laco.contains(&bloco.inicio) {
        fronteira_nmi(m, ctx, bloco.inicio);
    }
    let mut enderecos = Vec::with_capacity(bloco.nos.len());
    let ultimo = bloco.nos.len() - 1;
    for (indice, no) in bloco.nos.iter().enumerate() {
        let no_ctx = NoCtx {
            ctx,
            nz_mortas: analise.nz_mortas[indice_global + indice],
            todas_mortas: analise.todas_mortas[indice_global + indice],
            cair_para_seguinte: indice == ultimo && cair_para_seguinte,
        };
        let endereco = emitir_no(m, &no_ctx, no, &mut estado);
        enderecos.push(if indice == 0 {
            inicio_bloco
        } else {
            endereco
        });
    }
    // Queda para o bloco seguinte: N/Z materializam na saída.
    if !bloco.nos[ultimo].operacao.eh_terminadora() {
        materializar_nz(m, ctx, &mut estado);
        if !cair_para_seguinte {
            saltar_para(m, ctx, bloco.nos[ultimo].seguinte());
        }
    }
    enderecos
}

// ---------------------------------------------------------------------
// Geração da ROM pelo caminho semântico
// ---------------------------------------------------------------------

/// Gera a ROM .gbc rebaixando a IR semântica (etapa 3). Com `trace`
/// (oráculo, nº de quadros), o relatório inclui o custo estimado por
/// quadro da máquina do GBC contra o orçamento.
pub fn gerar_semantico(
    rom: &ines::Rom,
    programa: &ProgramaElevado,
    trace: Option<(&Trace, u64)>,
) -> Result<ResultadoGeracao, Erro> {
    if programa.blocos.is_empty() {
        return Err(Erro::SemInstrucoes);
    }
    let mut blocos: Vec<BlocoSemantico> = programa.blocos.clone();
    blocos.sort_by_key(|bloco| bloco.inicio);
    let analise = analisar(&blocos, vetor(rom, 0));
    let audio = detectar_audio_desacoplado(&blocos);
    let shims_coletados = coletar_shims(programa);
    let total_nos: usize = blocos.iter().map(|b| b.nos.len()).sum();
    let acessos_dinamicos = blocos
        .iter()
        .flat_map(|b| b.nos.iter())
        .filter(|no| no.efeito == EfeitoClassificado::AcessoDinamico)
        .count();

    // Índices globais por bloco (ordem dos blocos ordenados).
    let mut indice_global = Vec::with_capacity(blocos.len());
    let mut acumulado = 0usize;
    for bloco in &blocos {
        indice_global.push(acumulado);
        acumulado += bloco.nos.len();
    }

    let config_provisoria = ConfigRuntime {
        vetor_reset: vetor(rom, 1),
        vetor_nmi: vetor(rom, 0),
        vetor_irq: vetor(rom, 2),
        espelhamento: espelhamento_efetivo(rom),
        tem_chr: !rom.chr.is_empty(),
        quantidade_instrucoes: total_nos as u16,
        banco_prg0: 2,
        banco_prg1: 3,
        banco_chr: 4,
        banco_tabela: 5,
        prg_16k: rom.prg.len() <= 16 * 1024,
        tick_audio: audio.map_or(0, |audio| audio.tick),
        contador_triangulo: audio.map_or(0, |audio| audio.contador_triangulo),
    };
    let (runtime_provisorio, rotulos_provisorios) =
        montar_runtime(config_provisoria).map_err(Erro::Montagem)?;
    let base_shims = 0x0150 + runtime_provisorio.len() as u16;
    let (shims_bytes_provisorios, shims_provisorios) =
        gerar_shims(&shims_coletados, &rotulos_provisorios, base_shims)?;
    if base_shims as usize + shims_bytes_provisorios.len() > 0x4000 {
        return Err(Erro::RuntimeGrandeDemais {
            tamanho: runtime_provisorio.len() + shims_bytes_provisorios.len(),
        });
    }

    // Passagem de medida máxima (salto entre bancos, sem cair direto):
    // empacota blocos inteiros em bancos de código a partir do 1.
    let mapa_maximo: BTreeMap<u16, (u8, u16)> = blocos
        .iter()
        .flat_map(|b| b.nos.iter())
        .map(|no| (no.endereco, (250u8, 0x4000u16)))
        .collect();
    let ctx_maximo = Contexto {
        mapa: mapa_maximo,
        banco_atual: 1,
        runtime: rotulos_provisorios.clone(),
        shims: shims_provisorios.clone(),
        vetor_irq: vetor(rom, 2),
        banco_prg0: 2,
        banco_prg1: 3,
        rom_em_wram: rom.prg.len() <= 16 * 1024,
        prg_16k: rom.prg.len() <= 16 * 1024,
        audio,
    };
    let mut tamanhos_maximos = Vec::with_capacity(blocos.len());
    for (indice, bloco) in blocos.iter().enumerate() {
        let mut medidor = Montador::novo(0x4000);
        emitir_bloco(
            &mut medidor,
            &ctx_maximo,
            bloco,
            &analise,
            indice_global[indice],
            false,
        );
        tamanhos_maximos.push(medidor.bytes.len());
    }
    let mut banco_do_bloco = vec![0u8; blocos.len()];
    let mut bancos_codigo = 1usize;
    let mut usado_no_banco = 0usize;
    for indice in 0..blocos.len() {
        if usado_no_banco > 0 && usado_no_banco + tamanhos_maximos[indice] > 16 * 1024 {
            bancos_codigo += 1;
            usado_no_banco = 0;
        }
        banco_do_bloco[indice] = bancos_codigo as u8;
        usado_no_banco += tamanhos_maximos[indice];
    }

    let banco_prg0 = (1 + bancos_codigo) as u8;
    let banco_prg1 = banco_prg0 + 1;
    let banco_chr = banco_prg1 + 1;
    let bancos_chr = rom.chr.len().div_ceil(16 * 1024).max(1);
    let banco_tabela = banco_chr + bancos_chr as u8;
    let bancos_tabela = 8;
    if banco_tabela as usize + bancos_tabela > 250 {
        return Err(Erro::CodigoGrandeDemais {
            tamanho: tamanhos_maximos.iter().sum(),
            limite: 250 * 16 * 1024,
        });
    }
    let config = ConfigRuntime {
        banco_prg0,
        banco_prg1,
        banco_chr,
        banco_tabela,
        ..config_provisoria
    };
    let (runtime_bytes, rotulos) = montar_runtime(config).map_err(Erro::Montagem)?;
    debug_assert_eq!(runtime_bytes.len(), runtime_provisorio.len());
    let (shims_bytes, shims) = gerar_shims(&shims_coletados, &rotulos, base_shims)?;

    // Cair direto: o bloco seguinte na ordem é o sucessor de queda e
    // mora no mesmo banco (adjacência por construção do layout).
    let cair_para_seguinte = |indice: usize| -> bool {
        let bloco = &blocos[indice];
        let ultimo = &bloco.nos[bloco.nos.len() - 1];
        indice + 1 < blocos.len()
            && banco_do_bloco[indice + 1] == banco_do_bloco[indice]
            && blocos[indice + 1].inicio == ultimo.seguinte()
    };

    // Medida exata com bancos reais (endereços dummy) e atribuição.
    let mut mapa_bancos: BTreeMap<u16, (u8, u16)> = BTreeMap::new();
    for (indice, bloco) in blocos.iter().enumerate() {
        for no in &bloco.nos {
            mapa_bancos.insert(no.endereco, (banco_do_bloco[indice], 0x4000u16));
        }
    }
    let ctx_medida = Contexto {
        mapa: mapa_bancos,
        banco_atual: 1,
        runtime: rotulos.clone(),
        shims: shims.clone(),
        vetor_irq: vetor(rom, 2),
        banco_prg0,
        banco_prg1,
        rom_em_wram: rom.prg.len() <= 16 * 1024,
        prg_16k: rom.prg.len() <= 16 * 1024,
        audio,
    };
    let mut tamanhos = Vec::with_capacity(blocos.len());
    let mut deslocamentos: Vec<Vec<u16>> = Vec::with_capacity(blocos.len());
    for (indice, bloco) in blocos.iter().enumerate() {
        let ctx = Contexto {
            banco_atual: banco_do_bloco[indice],
            ..Contexto {
                mapa: ctx_medida.mapa.clone(),
                banco_atual: 1,
                runtime: rotulos.clone(),
                shims: shims.clone(),
                vetor_irq: vetor(rom, 2),
                banco_prg0,
                banco_prg1,
                rom_em_wram: ctx_medida.rom_em_wram,
                prg_16k: ctx_medida.prg_16k,
                audio,
            }
        };
        let mut medidor = Montador::novo(0x4000);
        let enderecos = emitir_bloco(
            &mut medidor,
            &ctx,
            bloco,
            &analise,
            indice_global[indice],
            cair_para_seguinte(indice),
        );
        tamanhos.push(medidor.bytes.len());
        deslocamentos.push(enderecos.iter().map(|e| e - 0x4000).collect());
    }
    let mut inicio_do_bloco = vec![0u16; blocos.len()];
    let mut cursor_por_banco = vec![0x4000u16; bancos_codigo + 1];
    for indice in 0..blocos.len() {
        let banco = banco_do_bloco[indice] as usize;
        inicio_do_bloco[indice] = cursor_por_banco[banco];
        cursor_por_banco[banco] += tamanhos[indice] as u16;
    }
    let mut mapa: BTreeMap<u16, (u8, u16)> = BTreeMap::new();
    for (indice, bloco) in blocos.iter().enumerate() {
        for (no, deslocamento) in bloco.nos.iter().zip(&deslocamentos[indice]) {
            mapa.insert(
                no.endereco,
                (banco_do_bloco[indice], inicio_do_bloco[indice] + deslocamento),
            );
        }
    }
    let tamanho_codigo: usize = tamanhos.iter().sum();
    let mut codigo_por_banco: Vec<Vec<u8>> = vec![Vec::new(); bancos_codigo + 1];
    for (indice, bloco) in blocos.iter().enumerate() {
        let ctx = Contexto {
            mapa: mapa.clone(),
            banco_atual: banco_do_bloco[indice],
            runtime: rotulos.clone(),
            shims: shims.clone(),
            vetor_irq: vetor(rom, 2),
            banco_prg0,
            banco_prg1,
            rom_em_wram: rom.prg.len() <= 16 * 1024,
            prg_16k: rom.prg.len() <= 16 * 1024,
            audio,
        };
        let mut montador = Montador::novo(inicio_do_bloco[indice]);
        emitir_bloco(
            &mut montador,
            &ctx,
            bloco,
            &analise,
            indice_global[indice],
            cair_para_seguinte(indice),
        );
        let (bytes, _) = montador.finalizar().map_err(Erro::Montagem)?;
        debug_assert_eq!(bytes.len(), tamanhos[indice]);
        codigo_por_banco[banco_do_bloco[indice] as usize].extend_from_slice(&bytes);
    }

    // Montagem da ROM (mesmo layout da 0.5.5 + shims no banco 0).
    let bancos_necessarios = banco_tabela as usize + bancos_tabela;
    let bancos = bancos_necessarios.next_power_of_two().max(8);
    let mut rom_gbc = vec![0u8; bancos * 16 * 1024];
    rom_gbc[0x0100] = 0x00;
    rom_gbc[0x0101] = 0xc3;
    rom_gbc[0x0102] = 0x50;
    rom_gbc[0x0103] = 0x01;
    rom_gbc[0x0104..0x0134].copy_from_slice(&LOGO_NINTENDO);
    rom_gbc[0x0134..0x0134 + 7].copy_from_slice(b"NES2GBC");
    rom_gbc[0x0143] = 0xc0;
    rom_gbc[0x0147] = 0x1a; // MBC5 + RAM, sem bateria
    rom_gbc[0x0148] = match bancos {
        8 => 2,
        16 => 3,
        32 => 4,
        64 => 5,
        128 => 6,
        _ => 7,
    };
    rom_gbc[0x0149] = 2;
    rom_gbc[0x014a] = 1;
    rom_gbc[0x014c] = 0;
    let rotina_vblank = *rotulos
        .get("rotina_vblank")
        .expect("runtime define rotina_vblank");
    rom_gbc[0x0040] = 0xc3;
    rom_gbc[0x0041..0x0043].copy_from_slice(&rotina_vblank.to_le_bytes());
    let rotina_stat_hud = *rotulos
        .get("rotina_stat_hud")
        .expect("runtime define rotina_stat_hud");
    rom_gbc[0x0048] = 0xc3;
    rom_gbc[0x0049..0x004b].copy_from_slice(&rotina_stat_hud.to_le_bytes());
    for vetor_interrupcao in [0x0050usize, 0x0058, 0x0060] {
        rom_gbc[vetor_interrupcao] = 0xd9;
    }
    rom_gbc[0x0150..0x0150 + runtime_bytes.len()].copy_from_slice(&runtime_bytes);
    let pos_shims = base_shims as usize;
    rom_gbc[pos_shims..pos_shims + shims_bytes.len()].copy_from_slice(&shims_bytes);
    for banco in 1..=bancos_codigo {
        let inicio_banco = banco * 16 * 1024;
        let bytes = &codigo_por_banco[banco];
        rom_gbc[inicio_banco..inicio_banco + bytes.len()].copy_from_slice(bytes);
    }
    let prg0 = &rom.prg[..16 * 1024];
    let prg1 = if rom.prg.len() >= 32 * 1024 {
        &rom.prg[16 * 1024..32 * 1024]
    } else {
        prg0
    };
    let pos_prg0 = banco_prg0 as usize * 16 * 1024;
    rom_gbc[pos_prg0..pos_prg0 + 16 * 1024].copy_from_slice(prg0);
    let pos_prg1 = banco_prg1 as usize * 16 * 1024;
    rom_gbc[pos_prg1..pos_prg1 + 16 * 1024].copy_from_slice(prg1);
    if !rom.chr.is_empty() {
        let pos_chr = banco_chr as usize * 16 * 1024;
        rom_gbc[pos_chr..pos_chr + rom.chr.len()].copy_from_slice(&rom.chr);
    }
    for (endereco, (banco, endereco_gbc)) in &mapa {
        let base = (endereco & 0x7fff) as usize;
        let indices: &[usize] = if rom.prg.len() <= 16 * 1024 {
            &[base & 0x3fff, (base & 0x3fff) | 0x4000]
        } else {
            &[base]
        };
        for &i in indices {
            let banco_tabela_i = banco_tabela as usize + i / 4096;
            let posicao = banco_tabela_i * 16 * 1024 + (i % 4096) * 4;
            rom_gbc[posicao] = *banco;
            rom_gbc[posicao + 2..posicao + 4].copy_from_slice(&endereco_gbc.to_le_bytes());
        }
    }
    let mut checksum_cabecalho: u8 = 0;
    for &byte in &rom_gbc[0x0134..=0x014c] {
        checksum_cabecalho = checksum_cabecalho.wrapping_sub(byte).wrapping_sub(1);
    }
    rom_gbc[0x014d] = checksum_cabecalho;
    let mut checksum_global: u16 = 0;
    for (indice, &byte) in rom_gbc.iter().enumerate() {
        if indice != 0x014e && indice != 0x014f {
            checksum_global = checksum_global.wrapping_add(byte as u16);
        }
    }
    rom_gbc[0x014e..0x0150].copy_from_slice(&checksum_global.to_be_bytes());

    let nomes_shims: Vec<&str> = shims_coletados.keys().map(|n| n.as_str()).collect();
    let mut relatorio = format!(
        "ROM .gbc gerado pela maquina semantica (etapa 3): {} KiB, MBC5, {} nos de IR em {} blocos \
         rebaixados para {} banco(s) de codigo, codigo SM83 de {} bytes; {} shims gerados especificos \
         por efeito ({} bytes no banco 0): {}; acessos dinamicos (rede de seguranca generica): {} nos; \
         cabecas de laco com fronteira de NMI: {}",
        rom_gbc.len() / 1024,
        total_nos,
        blocos.len(),
        bancos_codigo,
        tamanho_codigo,
        shims_coletados.len(),
        shims_bytes.len(),
        nomes_shims.join(", "),
        acessos_dinamicos,
        analise.cabeca_de_laco.len(),
    );
    if audio.is_some() {
        relatorio.push_str(
            "\ntick de audio desacoplado da logica (prova na IR: chamador unico,              entrega na fronteira de cabeca de laco, latch do triangulo)",
        );
    }
    relatorio.push_str(&format!("\n{}", programa.relatorio.resumo()));
    if let Some((trace, quadros)) = trace {
        let custo = maquina_gbc::custo_por_quadro(programa, trace, quadros);
        relatorio.push_str(&format!("\n{}", custo.resumo()));
    }

    let mut mapa_codigo: Vec<(u8, u16, u16)> = mapa
        .iter()
        .map(|(endereco_nes, (banco, endereco_gbc))| (*banco, *endereco_gbc, *endereco_nes))
        .collect();
    mapa_codigo.sort();
    Ok(ResultadoGeracao {
        rom_gbc,
        relatorio,
        instrucoes_traduzidas: total_nos,
        tamanho_codigo,
        rotulos_runtime: rotulos,
        mapa_codigo,
    })
}
