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
    AlvoDeslocamento, BlocoSemantico, Condicao, Destino, EfeitoClassificado, Fonte, Identidade,
    NoSemantico, Operacao, ProgramaElevado, Registrador,
};
use semantica::maquina_gbc;
use semantica::Trace;

use crate::estado::*;
use crate::montador::*;
use crate::runtime::{montar_runtime, CampoRuntime, ConfigRuntime, ModoApresentacaoRuntime, CAMPO_RUNTIME_VAZIO};
use crate::{espelhamento_do_perfil, vetor, Erro, ResultadoGeracao, LOGO_NINTENDO};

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
    /// Identidade (banco PRG, endereço NES) -> (banco MBC5, endereço GBC).
    mapa: BTreeMap<Identidade, (u8, u16)>,
    mapper: u16,
    bancos_prg: usize,
    banco_atual: u8,
    runtime: BTreeMap<String, u16>,
    shims: BTreeMap<String, u16>,
    vetor_irq: u16,
    banco_prg0: u8,
    banco_prg1: u8,
    rom_em_wram: bool,
    prg_16k: bool,
    audio: Option<AudioDesacoplado>,
    /// Teto da fila de NMI vindo do perfil (o RTI transfere a fila
    /// com este teto; antes era constante fixa 32, ignorando o perfil).
    teto_fila_nmi: u8,
    /// Sub-rotinas folha provadas para inline no JSR (etapa 11):
    /// endereco de entrada -> nos (sem o RTS final).
    folhas: BTreeMap<u16, Vec<NoSemantico>>,
    /// Entradas de sub-rotina simples provada (JSR/RTS simples).
    simples: BTreeSet<u16>,
    /// Nos RTS dentro de sub-rotina simples.
    retornos_simples: BTreeSet<Identidade>,
    /// Fusões de laços quentes multi-bloco por endereço da cabeça.
    fusoes: BTreeMap<u16, Fusao>,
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

    /// Identidade do alvo de controle vindo de `origem`, quando ela e
    /// conhecida estaticamente. UxROM: alvo fixo e o ultimo banco;
    /// alvo comutavel vindo de dentro da janela comutavel e o mesmo
    /// banco (desvio/chamada interna); vindo do fixo e ambiguo —
    /// None, e o despachante por banco resolve com o estado corrente.
    fn identidade_alvo(&self, origem: Identidade, endereco_nes: u16) -> Option<Identidade> {
        identidade_alvo(self.mapper, self.bancos_prg, self.prg_16k, origem, endereco_nes)
    }

    fn destino(&self, origem: Identidade, endereco_nes: u16) -> Option<(u8, u16)> {
        let identidade = self.identidade_alvo(origem, endereco_nes)?;
        self.mapa.get(&identidade).copied()
    }
}

/// Identidade estatica de um alvo de controle (ver Contexto).
fn identidade_alvo(
    mapper: u16,
    bancos_prg: usize,
    prg_16k: bool,
    origem: Identidade,
    endereco_nes: u16,
) -> Option<Identidade> {
    if endereco_nes < 0x8000 {
        return None;
    }
    match mapper {
        2 => {
            if endereco_nes >= 0xc000 {
                Some(((bancos_prg - 1) as u16, endereco_nes))
            } else if origem.1 < 0xc000 {
                Some((origem.0, endereco_nes))
            } else {
                None
            }
        }
        1 => None,
        _ => {
            let canonico = if prg_16k { endereco_nes | 0x4000 } else { endereco_nes };
            let banco = if prg_16k {
                0
            } else {
                u16::from(canonico >= 0xc000)
            };
            Some((banco, canonico))
        }
    }
}

/// Identidade do no seguinte em sequencia (atravessa $BFFF->$C000
/// para o banco fixo no UxROM; espelho no PRG de 16 KiB).
fn seguinte_identidade(mapper: u16, bancos_prg: usize, prg_16k: bool, no: &NoSemantico) -> Identidade {
    let seguinte = no.seguinte();
    if mapper == 2 && no.endereco < 0xc000 && seguinte >= 0xc000 {
        ((bancos_prg - 1) as u16, seguinte)
    } else if prg_16k {
        (0, seguinte | 0x4000)
    } else {
        (no.banco, seguinte)
    }
}

/// Análise prévia por nó (índice global na ordem dos blocos ordenados).
struct Analise {
    /// N/Z definidas aqui são sobrescritas antes de leitura/fronteira.
    nz_mortas: Vec<bool>,
    /// Todas as flags definidas aqui estão mortas (idem).
    todas_mortas: Vec<bool>,
    /// Bloco é cabeça de laço (fronteira de NMI na entrada).
    cabeca_de_laco: BTreeSet<Identidade>,
    /// Todos os alvos estáticos de desvio/salto/chamada e sucessores:
    /// a fusão de laço em lote só vale sem entrada pelo meio.
    alvos: BTreeSet<Identidade>,
}

fn analisar(
    blocos: &[BlocoSemantico],
    vetor_nmi: u16,
    mapper: u16,
    bancos_prg: usize,
    prg_16k: bool,
) -> Analise {
    // Cabeças de laço: alvo de desvio/salto vindo de endereço >= alvo
    // (identidade por banco: laço dentro do banco comutavel conta).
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
                    if let Some(identidade) =
                        identidade_alvo(mapper, bancos_prg, prg_16k, no.identidade(), alvo)
                    {
                        cabeca_de_laco.insert(identidade);
                    }
                }
            }
        }
    }
    // Dentro do manipulador de NMI não se entrega outro NMI; a
    // fronteira na cabeça dele só custaria ciclos.
    if let Some(identidade_nmi) = identidade_alvo(
        mapper,
        bancos_prg,
        prg_16k,
        (0, 0xc000),
        vetor_nmi,
    ) {
        cabeca_de_laco.remove(&identidade_nmi);
    }

    // Nós em ordem de endereço, com a marca de fronteira de cada um:
    // cabeça de laço ou barreira (JSR/RTS/JMP indireto/BRK) lê P antes
    // de executar, então a prova de flags mortas para antes dela.
    let mut nos: Vec<&NoSemantico> = blocos.iter().flat_map(|b| b.nos.iter()).collect();
    nos.sort_by_key(|no| no.identidade());
    let fronteira = |no: &NoSemantico| -> bool {
        cabeca_de_laco.contains(&no.identidade())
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
            && seguinte_identidade(mapper, bancos_prg, prg_16k, nos[j - 1]) == nos[j].identidade()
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
    let mut por_endereco: BTreeMap<Identidade, (bool, bool)> = BTreeMap::new();
    for (indice, no) in nos.iter().enumerate() {
        let (define, _) = define_usa(no.operacao);
        por_endereco.insert(
            no.identidade(),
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
            let (nz, todas) = por_endereco[&no.identidade()];
            nz_mortas.push(nz);
            todas_mortas.push(todas);
        }
    }
    let mut alvos = BTreeSet::new();
    for bloco in blocos {
        for (_, sucessor) in &bloco.sucessores {
            alvos.insert(*sucessor);
        }
        for no in &bloco.nos {
            let alvo = match no.operacao {
                Operacao::DesviarSe { destino, .. }
                | Operacao::Saltar(destino)
                | Operacao::Chamar(destino) => Some(destino),
                _ => None,
            };
            if let Some(alvo) = alvo {
                if let Some(identidade) =
                    identidade_alvo(mapper, bancos_prg, prg_16k, no.identidade(), alvo)
                {
                    alvos.insert(identidade);
                }
            }
        }
    }
    Analise {
        nz_mortas,
        todas_mortas,
        cabeca_de_laco,
        alvos,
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
fn detectar_audio_desacoplado(
    blocos: &[BlocoSemantico],
    mapper: u16,
) -> Option<AudioDesacoplado> {
    if mapper != 0 {
        return None;
    }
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


/// Sub-rotinas folha para inline (etapa 11): bloco unico curto
/// terminando em RTS, sem chamada/desvio/salto, sem efeito de
/// dispositivo, sem pilha, alcancado so por JSR (nenhum desvio,
/// salto ou sucessor mira a entrada nem o meio) e fora dos vetores
/// e do tick de audio. O par JSR/RTS nativo custa ~700 T; a folha
/// quente do Antarctic ($C228: INX/INY/DEC $90) e chamada ~8,5
/// vezes por quadro. Inline preserva registradores, flags e
/// memoria; os bytes de retorno que o JSR escreveria abaixo de S
/// nao sao escritos (pilha abaixo de S e rascunho; a folha nao le
/// pilha e nenhum desvio entra no meio).
fn detectar_folhas(
    blocos: &[BlocoSemantico],
    mapper: u16,
    bancos_prg: usize,
    prg_16k: bool,
) -> BTreeMap<u16, Vec<NoSemantico>> {
    // O bloco original continua emitido: outras entradas (queda,
    // desvio) seguem valendo; o inline so duplica o corpo no JSR.
    let _ = (mapper, bancos_prg, prg_16k);
    let mut chamadores = BTreeSet::new();
    for bloco in blocos {
        for no in &bloco.nos {
            if let Operacao::Chamar(destino) = no.operacao {
                chamadores.insert(destino);
            }
        }
    }
    let mut folhas = BTreeMap::new();
    for bloco in blocos {
        if bloco.nos.len() < 2 || bloco.nos.len() > 20 {
            continue;
        }
        if !chamadores.contains(&bloco.inicio) {
            continue;
        }
        let (ultimo, corpo) = bloco.nos.split_last().unwrap();
        if ultimo.operacao != Operacao::Retornar {
            continue;
        }
        let folha_ok = corpo.iter().all(|no| {
            no.efeito == EfeitoClassificado::Nenhum
                && matches!(
                    no.operacao,
                    Operacao::Carregar(..)
                        | Operacao::Armazenar(..)
                        | Operacao::Transferir { .. }
                        | Operacao::SomarComCarry(Fonte::Imediato(_))
                        | Operacao::SubtrairComCarry(Fonte::Imediato(_))
                        | Operacao::ELogico(Fonte::Imediato(_))
                        | Operacao::OuLogico(Fonte::Imediato(_))
                        | Operacao::OuExclusivo(Fonte::Imediato(_))
                        | Operacao::Comparar(_, Fonte::Imediato(_))
                        | Operacao::IncrementarMemoria(Destino::PaginaZero(_))
                        | Operacao::DecrementarMemoria(Destino::PaginaZero(_))
                        | Operacao::IncrementarRegistrador(_)
                        | Operacao::DecrementarRegistrador(_)
                        | Operacao::LimparCarry
                        | Operacao::DefinirCarry
                        | Operacao::SemOperacao
                )
        });
        if folha_ok {
            folhas.insert(bloco.inicio, corpo.to_vec());
        }
    }
    folhas
}


/// Sub-rotinas simples para JSR/RTS nativo enxuto (etapa 11).
/// Prova por sub-rotina: regiao alcancavel da entrada (desvios e
/// sequencia, sem atravessar RTS) sem operacao de pilha, sem salto
/// indireto, sem BRK/RTI, sem escrita na pagina da pilha nem
/// indireta, sem salto de cauda para outra sub-rotina chamada, e
/// entrada alcancada so por JSR (sem desvio, salto, queda ou alvo
/// indireto resolvido). Chamadas aninhadas sao livres: o quadro
/// simples fica intacto sob quadros gerais/folha. O RTS simples
/// confia na sentinela porque a prova garante o quadro.
/// Profundidade de pilha emulada dentro da regiao simples: PHA/PHP
/// +1, PLA/PLP -1 (nunca abaixo de 0, senao desempilha o retorno),
/// RTS so com profundidade 0, merges com profundidade unica. O
/// quadro simples empilha o retorno-1 emulado igual ao geral, entao
/// uso balanceado da pilha tem o mesmo efeito.
fn profundidade_pilha_ok(
    regiao: &BTreeSet<Identidade>,
    entrada: Identidade,
    por_identidade: &BTreeMap<Identidade, &BlocoSemantico>,
) -> bool {
    let mut profundidades: BTreeMap<Identidade, i32> = BTreeMap::new();
    let mut pilha = vec![(entrada, 0i32)];
    while let Some((id, profundidade)) = pilha.pop() {
        if !regiao.contains(&id) {
            return false;
        }
        match profundidades.get(&id) {
            Some(&existente) if existente == profundidade => continue,
            Some(_) => return false,
            None => {
                profundidades.insert(id, profundidade);
            }
        }
        let bloco = por_identidade[&id];
        let mut atual = profundidade;
        for no in &bloco.nos {
            match no.operacao {
                Operacao::EmpilharA | Operacao::EmpilharStatus => atual += 1,
                Operacao::DesempilharA | Operacao::DesempilharStatus => {
                    atual -= 1;
                    if atual < 0 {
                        return false;
                    }
                }
                Operacao::Retornar if atual != 0 => return false,
                _ => {}
            }
        }
        for (tipo, sucessor) in &bloco.sucessores {
            use descobrir::TipoAresta::*;
            if matches!(tipo, Chamada) {
                continue;
            }
            pilha.push((*sucessor, atual));
        }
    }
    true
}

fn detectar_simples(
    blocos: &[BlocoSemantico],
) -> (BTreeSet<u16>, BTreeSet<Identidade>) {
    let por_identidade: BTreeMap<Identidade, &BlocoSemantico> =
        blocos.iter().map(|b| (b.identidade(), b)).collect();
    let mut chamadores: BTreeMap<u16, Vec<Identidade>> = BTreeMap::new();
    let mut entradas_sem_jsr: BTreeSet<Identidade> = BTreeSet::new();
    for bloco in blocos {
        for (tipo, sucessor) in &bloco.sucessores {
            use descobrir::TipoAresta::*;
            if !matches!(tipo, Chamada) {
                entradas_sem_jsr.insert(*sucessor);
            }
        }
        for no in &bloco.nos {
            if let Operacao::Chamar(destino) = no.operacao {
                chamadores.entry(destino).or_default().push(no.identidade());
            }
        }
    }
    let mut candidatas: Vec<(u16, BTreeSet<Identidade>)> = Vec::new();
    for (entrada, _) in &chamadores {
        // Bloco de entrada (qualquer banco com esse inicio).
        let Some(bloco_entrada) = blocos.iter().find(|b| b.inicio == *entrada) else {
            continue;
        };
        if entradas_sem_jsr.contains(&bloco_entrada.identidade()) {
            continue;
        }
        // Regiao alcancavel sem atravessar RTS/RTI.
        let mut regiao: BTreeSet<Identidade> = BTreeSet::new();
        let mut pilha = vec![bloco_entrada.identidade()];
        let mut ok = true;
        while let Some(id) = pilha.pop() {
            if !regiao.insert(id) {
                continue;
            }
            let Some(bloco) = por_identidade.get(&id) else {
                ok = false;
                break;
            };
            for no in &bloco.nos {
                match no.operacao {
                    // PHA/PLA balanceados sao provados pela analise
                    // de profundidade abaixo; TXS muda S absoluto.
                    Operacao::TransferirParaPilha
                    | Operacao::SaltarIndireto(_)
                    | Operacao::Interromper
                    | Operacao::RetornarInterrupcao => ok = false,
                    Operacao::Armazenar(_, destino)
                    | Operacao::IncrementarMemoria(destino)
                    | Operacao::DecrementarMemoria(destino) => {
                        match destino {
                            Destino::Absoluto(e) if (0x0100..0x0200).contains(&e) => {
                                ok = false
                            }
                            Destino::AbsolutoX(e) | Destino::AbsolutoY(e)
                                if (0x0001..0x0200).contains(&e) =>
                            {
                                ok = false
                            }
                            Destino::IndiretoX(_) | Destino::IndiretoY(_) => ok = false,
                            _ => {}
                        }
                    }
                    Operacao::Saltar(destino)
                        if chamadores.contains_key(&destino) && destino != *entrada =>
                    {
                        ok = false // salto de cauda
                    }
                    _ => {}
                }
            }
            if !ok {
                break;
            }
            // Arestas da regiao: desvio, salto e queda, incluindo a
            // sequencia apos um JSR aninhado (continuacao da propria
            // sub-rotina; a regiao comeca na entrada dela, nao no
            // chamador).
            for (tipo, sucessor) in &bloco.sucessores {
                use descobrir::TipoAresta::*;
                if matches!(tipo, Chamada) {
                    continue;
                }
                pilha.push(*sucessor);
            }
        }
        if !ok {
            continue;
        }
        // Tem de ter RTS na regiao; exclusividade conferida abaixo.
        let tem_rts = regiao.iter().any(|id| {
            por_identidade[id]
                .nos
                .iter()
                .any(|no| no.operacao == Operacao::Retornar)
        });
        if tem_rts && profundidade_pilha_ok(&regiao, bloco_entrada.identidade(), &por_identidade)
        {
            candidatas.push((*entrada, regiao));
        }
    }
    // Exclusividade: bloco de regiao simples nao pode ser alcancado
    // de fora dela (desvio/queda de outra regiao ou entrada de
    // outra sub-rotina), senao o RTS simples seria alcancado sem o
    // quadro simples (RTS compartilhado quebra). Bloco em duas
    // regioes candidatas desqualifica as duas.
    let mut contagem_regiao: BTreeMap<Identidade, usize> = BTreeMap::new();
    for (_, regiao) in &candidatas {
        for id in regiao {
            *contagem_regiao.entry(*id).or_default() += 1;
        }
    }
    let mut simples = BTreeSet::new();
    let mut retornos = BTreeSet::new();
    for (entrada, regiao) in &candidatas {
        // Entrada externa: aresta nao-chamada de bloco fora da
        // regiao para dentro dela (sucessor interno nao conta).
        let entrada_externa = blocos.iter().any(|bloco| {
            !regiao.contains(&bloco.identidade())
                && bloco.sucessores.iter().any(|(tipo, sucessor)| {
                    use descobrir::TipoAresta::*;
                    !matches!(tipo, Chamada) && regiao.contains(sucessor)
                })
        });
        let exclusiva = !entrada_externa
            && regiao.iter().all(|id| {
                contagem_regiao[id] == 1
                    && !chamadores
                        .keys()
                        .any(|outra| outra != entrada && por_identidade[id].inicio == *outra)
            });
        if !exclusiva {
            continue;
        }
        simples.insert(*entrada);
        for id in regiao {
            for no in &por_identidade[id].nos {
                if no.operacao == Operacao::Retornar {
                    retornos.insert(no.identidade());
                }
            }
        }
    }
    (simples, retornos)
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
    /// Escrita em registrador de mapper em endereco estatico
    /// (etapa 8): HL = endereco, A = valor, via escrever_interno.
    EscritaMapper(u16),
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
        EscritaMapper => {
            return Some((
                format!("escrever_mapper_{endereco:04x}"),
                CorpoShim::EscritaMapper(endereco),
            ))
        }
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
                // escrever_ppu_dados preserva BC/DE (etapa 7):
                // salto de cauda, sem push/call/pop.
                m.ld_mem_a(TEMP1);
                if *corpo_nome == "escrever_ppu_dados" {
                    m.jp(rotina(corpo_nome));
                } else {
                    m.push_bc();
                    m.push_de();
                    m.call(rotina(corpo_nome));
                    m.pop_de();
                    m.pop_bc();
                    m.ret();
                }
            }
            CorpoShim::LeituraPpu(corpo_nome) => {
                // ler_ppu_estado e ler_ppu_oam preservam BC/DE
                // (etapa 7): salto de cauda, sem push/call/pop.
                if *corpo_nome == "ler_ppu_estado" || *corpo_nome == "ler_ppu_oam" {
                    m.jp(rotina(corpo_nome));
                } else {
                    m.push_bc();
                    m.push_de();
                    m.call(rotina(corpo_nome));
                    m.pop_de();
                    m.pop_bc();
                    m.ret();
                }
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
                // ler_joypad preserva BC/DE (etapa 7): cauda.
                m.jp(rotina("ler_joypad"));
            }
            CorpoShim::EscritaMapper(endereco) => {
                m.push_bc();
                m.push_de();
                m.ld_hl_imm(*endereco);
                m.call(rotina("escrever_interno"));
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
    } else if ctx.mapper == 2 && base >= 0x8000 && base < 0xc000 {
        // Janela comutavel: o banco so se sabe executando.
        Acesso::Generico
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
                if ctx.mapper == 2 && endereco < 0xc000 {
                    Acesso::Generico // banco comutavel corrente
                } else {
                    Acesso::Rom(banco_rom(ctx, endereco))
                }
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
            } else if matches!(ctx.mapper, 2 | 3) && base >= 0x7f00 {
                // Pode cair em registrador de mapper: rede generica.
                Acesso::Generico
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
            m.ld_hl_imm(RAM_NES | e as u16);
            if e < 0xff {
                m.ld_a_hl_mais();
            } else {
                // Ponteiro em $FF: o byte alto vem de $00 (wrap).
                m.ld_r_r(REG_A, REG_HL);
                m.inc_r(REG_L);
            }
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
    m.ldh_imm_a((TEMP0 & 0xff) as u8);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ei();
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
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
    // ROM primeiro (etapa 11): leitura dinamica quente e tabela
    // na PRG; RAM/SRAM/PPU pagam uma comparacao a mais.
    let rotulo_rom = m.rotulo_local("ler_rom");
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x80);
    m.jr_cond_rotulo(COND_NC, &rotulo_rom);
    m.cp_imm(0x20);
    m.jr_cond_rotulo(COND_C, &rotulo_ram);
    m.cp_imm(0x60);
    m.jr_cond_rotulo(COND_C, &rotulo_generico);
    m.jr_rotulo(&rotulo_sram);
    m.rotulo(&rotulo_rom);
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
    if ctx.mapper == 2 {
        // Banco comutavel corrente do UxROM.
        m.ld_a_mem(MAPPER_BANCO_PRG);
        m.add_a_imm(ctx.banco_prg0);
    } else {
        m.ld_r_imm(REG_A, ctx.banco_prg0);
    }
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
            if matches!(ctx.mapper, 2 | 3) {
                // Escrita em $8000+ e registrador de mapper.
                m.jr_cond_rotulo(COND_NC, &rotulo_generico);
            } else {
                m.jr_cond_rotulo(COND_NC, &rotulo_fim);
            }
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
fn saltar_para(m: &mut Montador, ctx: &Contexto, origem: Identidade, endereco_nes: u16) {
    match ctx.destino(origem, endereco_nes) {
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
    /// O no seguinte e cabeca de laco: o retorno nativo do JSR
    /// (etapa 7) precisa passar pela fronteira de NMI que o mapa
    /// poria na entrada do bloco.
    seguinte_cabeca: bool,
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
                saltar_para(m, ctx, no.identidade(), destino);
                m.rotulo(&fim);
            } else {
                let tomado = m.rotulo_local("desvio_tomado");
                m.jr_cond_rotulo(if tomado_quando_um { COND_NZ } else { COND_Z }, &tomado);
                saltar_para(m, ctx, no.identidade(), no.seguinte());
                m.rotulo(&tomado);
                saltar_para(m, ctx, no.identidade(), destino);
            }
        }
        Operacao::Saltar(destino) => {
            materializar_nz(m, ctx, estado);
            saltar_para(m, ctx, no.identidade(), destino);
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
        // Folha provada (etapa 11): inline dos nos da sub-rotina,
        // sem par JSR/RTS. E exato na entrada (materializado) e na
        // saida (materializado de novo), como numa chamada real.
        Operacao::Chamar(destino) if ctx.folhas.contains_key(&destino) => {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            for no_folha in ctx.folhas[&destino].clone() {
                let ctx_folha = NoCtx {
                    ctx,
                    nz_mortas: false,
                    todas_mortas: false,
                    cair_para_seguinte: true,
                    seguinte_cabeca: false,
                };
                emitir_no(m, &ctx_folha, &no_folha, estado);
            }
            materializar_nz(m, ctx, estado);
            estado.nz_preguicoso = None;
            if no_ctx.seguinte_cabeca {
                fronteira_nmi(m, ctx, no.seguinte());
            }
        }
        // Sub-rotina simples provada (etapa 11): quadro nativo
        // enxuto com sentinela, sem profundidade/banco/checks.
        Operacao::Chamar(destino)
            if ctx.simples.contains(&destino)
                && ctx.destino(no.identidade(), destino).is_some() =>
        {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            let retorno_menos_um = no.seguinte().wrapping_sub(1);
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
            let (banco, endereco_gbc) = ctx.destino(no.identidade(), destino).unwrap();
            m.ld_r_imm(REG_A, banco);
            m.ld_hl_imm(endereco_gbc);
            m.call(ctx.rotina("chamar_simples"));
            estado.nz_preguicoso = None;
            if no_ctx.seguinte_cabeca {
                fronteira_nmi(m, ctx, no.seguinte());
            }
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
            // Retorno nativo (etapa 7): registra retorno-1 e banco
            // do chamador nas pilhas paralelas indexadas pela
            // profundidade e faz CALL (mesmo banco) ou CALL
            // chamar_banco (entre bancos). O RTS confere o par
            // desempilhado contra o registrado antes de voltar:
            // truque de RTS, pilha adulterada ou TXS caem no
            // despachante com o quadro nativo descartado. O banco
            // do chamador e restaurado no RTS porque a sub-rotina
            // pode saltar entre bancos (tail jump). di/ei: a
            // sequencia usa A/HL e o slot da profundidade; uma
            // interrupcao no meio com JSR no manipulador usaria o
            // slot seguinte, mas destruiria A/HL da sequencia.
            // Destino desconhecido mantem o caminho antigo.
            match ctx.destino(no.identidade(), destino) {
                Some((banco, endereco_gbc)) => {
                    m.di();
                    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
                    m.inc_r(REG_A);
                    m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
                    // BANCO_PILHA_JSR[profundidade] = banco chamador.
                    m.add_a_imm((BANCO_PILHA_JSR & 0xff) as u8);
                    m.ld_r_r(REG_L, REG_A);
                    m.ld_r_imm(REG_H, (BANCO_PILHA_JSR >> 8) as u8);
                    m.ldh_a_imm((BANCO_CODIGO & 0xff) as u8);
                    m.ld_r_r(REG_HL, REG_A);
                    // Retorno-1 no quadro nativo, sob o retorno do
                    // CALL: o RTS o confere com o par desempilhado.
                    m.ld_hl_imm(retorno_menos_um);
                    m.push_hl();
                    m.ei();
                    if banco == ctx.banco_atual {
                        m.call(endereco_gbc);
                    } else {
                        m.ld_r_imm(REG_A, banco);
                        m.ld_hl_imm(endereco_gbc);
                        m.call(ctx.rotina("chamar_banco"));
                    }
                    if no_ctx.seguinte_cabeca {
                        fronteira_nmi(m, ctx, no.seguinte());
                    }
                }
                None => {
                    // Destino ambiguo (janela comutavel do UxROM) ou
                    // nao elevado: despachante por banco. Quadro
                    // sentinela na pilha nativa para o RTS do chamado
                    // nao consumir um quadro de JSR externo: o par
                    // conferido nao bate e ele cai no despachante com
                    // a profundidade restaurada.
                    m.di();
                    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
                    m.inc_r(REG_A);
                    m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
                    m.ld_hl_imm(0xffff);
                    m.push_hl();
                    m.push_hl();
                    m.ei();
                    m.ld_hl_imm(destino);
                    m.jp(ctx.rotina("despachar"));
                }
            }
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
        Operacao::Retornar if ctx.retornos_simples.contains(&no.identidade()) => {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            m.jp(ctx.rotina("retorno_simples"));
        }
        Operacao::Retornar => {
            materializar_nz(m, ctx, estado);
            endereco_mapa = m.aqui();
            // Desempilha o par emulado: S += 2, TEMP0/TEMP1 = retorno-1.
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
            m.ld_mem_a(TEMP1);
            // Retorno nativo (etapa 7) so com quadro de JSR aberto e
            // par conferindo byte a byte com o registrado pelo JSR.
            // Sem quadro (RTS no nivel principal) ou sem conferir
            // (truque de RTS/pilha adulterada), despachante como
            // antes, com o quadro nativo descartado. di/ei pela
            // mesma razao do JSR: slot e A/HL nao podem ser
            // atravessados por interrupcao com JSR no manipulador.
            let sem_quadro = m.rotulo_local("rts_sem_quadro");
            let confere = m.rotulo_local("rts_confere");
            let laco_quadros = m.rotulo_local("rts_laco_quadros");
            let quadro_simples = m.rotulo_local("rts_quadro_simples");
            let nao_confere = m.rotulo_local("rts_nao_confere");
            m.di();
            m.rotulo(&laco_quadros);
            m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_Z, &sem_quadro);
            // Retorno nativo guardado em TEMP2/TEMP3 e retorno-1 do
            // quadro em HL; confere lo e hi com o par desempilhado.
            // (EX [SP],HL nao existe no SM83: E3 e opcode ilegal e
            // trava a CPU no hardware/PyBoy.)
            m.pop_hl(); // retorno nativo (ou trampolim/sentinela)
            m.ld_r_r(REG_A, REG_L);
            m.ldh_imm_a((TEMP2 & 0xff) as u8);
            m.ld_r_r(REG_A, REG_H);
            m.ldh_imm_a((TEMP3 & 0xff) as u8);
            m.pop_hl(); // retorno-1 esperado (ou banco do quadro simples)
            m.ldh_a_imm((TEMP0 & 0xff) as u8);
            m.cp_r(REG_L);
            m.jr_cond_rotulo(COND_NZ, &quadro_simples);
            m.ldh_a_imm((TEMP1 & 0xff) as u8);
            m.cp_r(REG_H);
            m.jr_cond_rotulo(COND_Z, &confere);
            m.rotulo(&quadro_simples);
            // Nao confere. Quadro simples abandonado: retorno =
            // sentinela $FFFF e o segundo par e [banco|F] (nunca
            // $FFFF); consome o retorno do chamador e volta nele,
            // com o S ja ajustado acima. Sentinela de destino
            // desconhecido e [$FFFF][$FFFF]: descarta e segue.
            m.ldh_a_imm((TEMP2 & 0xff) as u8);
            m.cp_imm(0xff);
            m.jr_cond_rotulo(COND_NZ, &nao_confere);
            m.ldh_a_imm((TEMP3 & 0xff) as u8);
            m.cp_imm(0xff);
            m.jr_cond_rotulo(COND_NZ, &nao_confere);
            m.ld_r_r(REG_A, REG_L);
            m.cp_imm(0xff);
            m.jr_cond_rotulo(COND_Z, &nao_confere);
            // A = banco do chamador do quadro simples (byte baixo).
            m.ld_r_r(REG_A, REG_L);
            m.ld_mem_a(TEMP1);
            m.inc_sp();
            m.inc_sp(); // descarta o destino do quadro simples
            m.pop_hl(); // retorno do chamador
            m.ld_a_mem(TEMP1);
            m.jp(ctx.rotina("retorno_rts"));
            m.rotulo(&nao_confere);
            // Truque de RTS (PLA/PLA/RTS): o par emulado e o retorno
            // de um ancestral. Descarta este quadro e tenta o
            // proximo: sem isso o quadro do ancestral vazava na
            // pilha nativa (4 bytes/quadro ate invadir a HRAM).
            m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
            m.dec_r(REG_A);
            m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
            m.jr_rotulo(&laco_quadros);
            m.rotulo(&confere);
            // Confere: profundidade--, HL = retorno nativo, A = banco
            // do chamador, volta pela cauda no banco 0.
            m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
            m.dec_r(REG_A);
            m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
            m.inc_r(REG_A);
            m.add_a_imm((BANCO_PILHA_JSR & 0xff) as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_H, (BANCO_PILHA_JSR >> 8) as u8);
            m.ld_r_r(REG_A, REG_HL);
            m.ld_mem_a(TEMP1); // banco do chamador (TEMP1 livre aqui)
            m.ldh_a_imm((TEMP3 & 0xff) as u8);
            m.ld_r_r(REG_H, REG_A);
            m.ldh_a_imm((TEMP2 & 0xff) as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(TEMP1);
            // A troca de banco tem de acontecer no banco 0: depois
            // de ld [$2000],a as instrucoes seguintes seriam
            // buscadas no banco novo, nos mesmos enderecos.
            m.jp(ctx.rotina("retorno_rts"));
            m.rotulo(&sem_quadro);
            m.ei();
            m.ldh_a_imm((TEMP0 & 0xff) as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ldh_a_imm((TEMP1 & 0xff) as u8);
            m.ld_r_r(REG_H, REG_A);
            m.inc_hl();
            m.jp(ctx.rotina("despachar"));
        }
        Operacao::RetornarInterrupcao => {
            // Reconcilia a pilha nativa com o snapshot da entrada do
            // NMI (etapa 11): PLA/PLA/RTS/TXS dentro do manipulador
            // abandonam quadros nativos; restaurar PROF/SP aqui
            // impede o vazamento de 4 bytes/quadro que invadia a
            // HRAM e congelava a ROM no soak. So quando EM_NMI=1
            // (RTI fora de manipulador nao tem snapshot valido).
            let sem_snapshot = m.rotulo_local("rti_sem_snapshot");
            m.ld_a_mem(EM_NMI);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_Z, &sem_snapshot);
            m.di();
            m.ld_a_mem(PROF_NMI);
            m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
            m.ld_a_mem(SP_NMI);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(SP_NMI + 1);
            m.ld_r_r(REG_H, REG_A);
            m.ld_sp_hl();
            m.ei();
            m.rotulo(&sem_snapshot);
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
            m.cp_imm(ctx.teto_fila_nmi.saturating_add(1));
            m.jr_cond_rotulo(COND_C, &fila_pronta);
            m.ld_r_imm(REG_A, ctx.teto_fila_nmi);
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
/// Padrão de laço de upload para $2007 reconhecido para fusão em
/// lote (etapa 10, equivalência nativa): o laço inteiro vira uma
/// chamada à rotina em bloco do runtime, com o mesmo estado final
/// de registradores, flags, memória e endereço VRAM.
enum PadraoLote {
    /// STA $2007; DEX; BNE (A invariante, X termina em 0).
    PreencherX,
    /// STA $2007; DEY; BNE (A invariante, Y termina em 0).
    PreencherY,
    /// STA $2007; DEC $zp; BNE (contador termina em 0).
    PreencherZp(u8),
    /// LDA $base,Y; STA $2007; INY; DEX; BNE, base na RAM do NES.
    CopiarAbsY(u16),
    /// LDA $fonte,Y; STA $destino,Y; INY; DEC $zp; BNE (RAM->RAM).
    CopiarRamAbsY { fonte: u16, destino: u16, zp: u8 },
    /// STA ($zp),Y; INY; CPY #limite; BNE (preencher indireto).
    PreencherIndY { zp: u8, limite: u8 },
    /// LDA $fonte,X/Y; STA $destino,X/Y; INX/INY; DEC $zp ou
    /// CPX/CPY #limite; BNE (ROM->RAM, etapa 11). A rotina
    /// copiar_rom_ram troca o banco uma vez por laco.
    CopiarRomRam {
        fonte: u16,
        destino: u16,
        fonte_x: bool,
        destino_y: bool,
        incrementa_x: bool,
        incrementa_y: bool,
        contagem: ContagemLote,
    },
    /// LDA $4016; LSR A; ROL $zp1; LDA $4017; LSR A; ROL $zp2;
    /// DEY; BNE (leitura dos joypads, etapa 11).
    LerJoypads { zp1: u8, zp2: u8 },
}

#[derive(Clone, Copy)]
enum ContagemLote {
    DecZp(u8),
    Limite(u8),
}

fn reconhecer_lote(bloco: &BlocoSemantico, analise: &Analise) -> Option<PadraoLote> {
    // Nenhum salto externo pode mirar o meio do laço: a fusão só
    // existe entrando pela cabeça.
    if bloco.nos[1..]
        .iter()
        .any(|no| analise.alvos.contains(&no.identidade()))
    {
        return None;
    }
    let ops: Vec<Operacao> = bloco.nos.iter().map(|no| no.operacao).collect();
    let desvio_volta = |op: Operacao| {
        matches!(
            op,
            Operacao::DesviarSe {
                condicao: Condicao::Diferente,
                destino
            } if destino == bloco.inicio
        )
    };
    let armazena_2007 = |op: Operacao| {
        matches!(
            op,
            Operacao::Armazenar(Registrador::A, Destino::Absoluto(0x2007))
        )
    };
    match ops.as_slice() {
        [a, Operacao::DecrementarRegistrador(Registrador::X), b]
            if armazena_2007(*a) && desvio_volta(*b) =>
        {
            Some(PadraoLote::PreencherX)
        }
        [a, Operacao::DecrementarRegistrador(Registrador::Y), b]
            if armazena_2007(*a) && desvio_volta(*b) =>
        {
            Some(PadraoLote::PreencherY)
        }
        [a, Operacao::DecrementarMemoria(Destino::PaginaZero(zp)), b]
            if armazena_2007(*a) && desvio_volta(*b) =>
        {
            Some(PadraoLote::PreencherZp(*zp))
        }
        [
            Operacao::Carregar(Registrador::A, Fonte::AbsolutoY(base)),
            a,
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::DecrementarRegistrador(Registrador::X),
            b,
        ] if armazena_2007(*a) && desvio_volta(*b) && *base < 0x2000 => {
            Some(PadraoLote::CopiarAbsY(*base))
        }
        [
            Operacao::Carregar(Registrador::A, Fonte::AbsolutoY(fonte)),
            Operacao::Armazenar(Registrador::A, Destino::AbsolutoY(destino)),
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::DecrementarMemoria(Destino::PaginaZero(zp)),
            b,
        ] if desvio_volta(*b) && *fonte < 0x2000 && *destino < 0x2000 => {
            Some(PadraoLote::CopiarRamAbsY {
                fonte: *fonte,
                destino: *destino,
                zp: *zp,
            })
        }
        [
            Operacao::Armazenar(Registrador::A, Destino::IndiretoY(zp)),
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::Comparar(Registrador::Y, Fonte::Imediato(limite)),
            b,
        ] if desvio_volta(*b) => Some(PadraoLote::PreencherIndY {
            zp: *zp,
            limite: *limite,
        }),
        [
            Operacao::Carregar(Registrador::A, Fonte::Absoluto(0x4016)),
            Operacao::DeslocarDireita(AlvoDeslocamento::Acumulador),
            Operacao::RotacionarEsquerda(AlvoDeslocamento::Memoria(Destino::PaginaZero(zp1))),
            Operacao::Carregar(Registrador::A, Fonte::Absoluto(0x4017)),
            Operacao::DeslocarDireita(AlvoDeslocamento::Acumulador),
            Operacao::RotacionarEsquerda(AlvoDeslocamento::Memoria(Destino::PaginaZero(zp2))),
            Operacao::DecrementarRegistrador(Registrador::Y),
            b,
        ] if desvio_volta(*b) => Some(PadraoLote::LerJoypads {
            zp1: *zp1,
            zp2: *zp2,
        }),
        _ => reconhecer_copiar_rom_ram(&ops, &desvio_volta),
    }
}

/// Padroes de copia ROM->RAM de bloco unico (etapa 11).
fn reconhecer_copiar_rom_ram(
    ops: &[Operacao],
    desvio_volta: &dyn Fn(Operacao) -> bool,
) -> Option<PadraoLote> {
    let (fonte, fonte_x, destino, destino_y, resto) = match ops {
        [
            Operacao::Carregar(Registrador::A, Fonte::AbsolutoY(fonte)),
            Operacao::Armazenar(Registrador::A, Destino::AbsolutoY(destino)),
            resto @ ..,
        ] => (*fonte, false, *destino, true, resto),
        [
            Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte)),
            Operacao::Armazenar(Registrador::A, Destino::AbsolutoX(destino)),
            resto @ ..,
        ] => (*fonte, true, *destino, false, resto),
        [
            Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte)),
            Operacao::Armazenar(Registrador::A, Destino::AbsolutoY(destino)),
            resto @ ..,
        ] => (*fonte, true, *destino, true, resto),
        _ => return None,
    };
    if fonte < 0x8000 || destino >= 0x2000 {
        return None;
    }
    let (incrementa_x, incrementa_y, contagem) = match resto {
        [
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::DecrementarMemoria(Destino::PaginaZero(zp)),
            b,
        ] if !fonte_x && desvio_volta(*b) => (false, true, ContagemLote::DecZp(*zp)),
        [
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::Comparar(Registrador::Y, Fonte::Imediato(limite)),
            b,
        ] if !fonte_x && desvio_volta(*b) => (false, true, ContagemLote::Limite(*limite)),
        [
            Operacao::IncrementarRegistrador(Registrador::X),
            Operacao::DecrementarMemoria(Destino::PaginaZero(zp)),
            b,
        ] if fonte_x && !destino_y && desvio_volta(*b) => {
            (true, false, ContagemLote::DecZp(*zp))
        }
        [
            Operacao::IncrementarRegistrador(Registrador::X),
            Operacao::Comparar(Registrador::X, Fonte::Imediato(limite)),
            b,
        ] if fonte_x && !destino_y && desvio_volta(*b) => {
            (true, false, ContagemLote::Limite(*limite))
        }
        [
            Operacao::IncrementarRegistrador(Registrador::X),
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::DecrementarMemoria(Destino::PaginaZero(zp)),
            b,
        ] if fonte_x && destino_y && desvio_volta(*b) => {
            (true, true, ContagemLote::DecZp(*zp))
        }
        _ => return None,
    };
    Some(PadraoLote::CopiarRomRam {
        fonte,
        destino,
        fonte_x,
        destino_y,
        incrementa_x,
        incrementa_y,
        contagem,
    })
}

/// Copia ROM->RAM emitida inline no banco de codigo (etapa 11):
/// a rotina no banco 0 nao cabia junto das propostas da faixa.
/// HL = fonte NES, DE = destino GBC, B = quantidade (0 = 256);
/// devolve A = ultimo byte. Ver guardas no corpo.
fn emitir_copiar_rom_ram_inline(m: &mut Montador, ctx: &Contexto) {
    let generico = m.rotulo_local("copiar_rom_generico");
    let generico_ok = m.rotulo_local("copiar_rom_generico_ok");
    let destino_ok = m.rotulo_local("copiar_rom_destino_ok");
    let rapido = m.rotulo_local("copiar_rom_rapido");
    let banco1 = m.rotulo_local("copiar_rom_banco1");
    let banco_pronto = m.rotulo_local("copiar_rom_banco_pronto");
    let laco = m.rotulo_local("copiar_rom_laco");
    let alto = m.rotulo_local("copiar_rom_alto");
    let fim = m.rotulo_local("copiar_rom_fim");
    // copiar_rom_ram (etapa 11): HL = fonte NES (ja com indice),
    // DE = destino GBC na RAM espelhada ($C000-$C7FF), B = quantidade
    // (0 = 256); devolve A = ultimo byte. Caminho rapido troca o
    // banco (WRAM da PRG 16 KiB ou MBC5) uma vez por laco em vez de
    // uma vez por byte; guarda de trecho/destino fora do caminho
    // rapido cai no laco generico byte a byte pelo ler_memoria, com
    // o mesmo efeito (espelho e wrap incluidos).
    // inicio inline
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, &generico);
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_C, &generico);
    if ctx.mapper == 2 {
        // Janela comutavel do UxROM: banco corrente, generico.
        m.cp_imm(0xc0);
        m.jp_cond_rotulo(COND_C, &generico);
    }
    m.ld_r_r(REG_A, REG_D);
    m.cp_imm(0xc0);
    m.jp_cond_rotulo(COND_C, &generico);
    m.cp_imm(0xc8);
    m.jp_cond_rotulo(COND_NC, &generico);
    // Destino nao cruza o espelho: E + B <= 256.
    m.ld_r_r(REG_A, REG_E);
    m.add_a_r(REG_B);
    m.jp_cond_rotulo(COND_Z, &destino_ok);
    m.jp_cond_rotulo(COND_C, &generico);
    m.rotulo(&destino_ok);
    // Fonte nao cruza o trecho: L + B com carry so cruza pagina;
    // cruza trecho se a pagina e a ultima do trecho.
    m.ld_r_r(REG_A, REG_L);
    m.add_a_r(REG_B);
    m.jp_cond_rotulo(COND_NC, &rapido);
    if ctx.rom_em_wram {
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x0f);
        m.cp_imm(0x0f);
        m.jp_cond_rotulo(COND_Z, &generico);
    } else {
        m.ld_r_r(REG_A, REG_H);
        m.cp_imm(0xbf);
        m.jp_cond_rotulo(COND_Z, &generico);
        m.cp_imm(0xff);
        m.jp_cond_rotulo(COND_Z, &generico);
    }
    m.rotulo(&rapido);
    if ctx.rom_em_wram {
        // Banco WRAM do trecho de 4 KiB: trecho 0 no banco 1,
        // trechos 1-3 nos bancos 5-7 (ver banco_rom no rebaixador).
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x30);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.or_r(REG_A);
        m.jp_cond_rotulo(COND_Z, &banco1);
        m.add_a_imm(4);
        m.jr_rotulo(&banco_pronto);
        m.rotulo(&banco1);
        m.ld_r_imm(REG_A, 1);
        m.rotulo(&banco_pronto);
        m.di();
        m.ldh_imm_a(0x70);
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x0f);
        m.or_imm(0xd0);
        m.ld_r_r(REG_H, REG_A);
        m.rotulo(&laco);
        m.ld_a_hl_mais();
        m.ld_de_a();
        m.inc_r(REG_E);
        m.dec_r(REG_B);
        m.jr_cond_rotulo(COND_NZ, &laco);
        m.ld_r_imm(REG_A, 1);
        m.ldh_imm_a(0x70);
        m.ei();
        m.dec_de();
        m.ld_a_de();
        m.jr_rotulo(&fim);
    } else {
        m.ld_r_r(REG_A, REG_H);
        m.cp_imm(0xc0);
        m.jp_cond_rotulo(COND_NC, &alto);
        m.ld_r_imm(REG_A, ctx.banco_prg0);
        m.jr_rotulo(&banco_pronto);
        m.rotulo(&alto);
        m.ld_r_imm(REG_A, ctx.banco_prg1);
        m.rotulo(&banco_pronto);
        m.di();
        m.ld_mem_a(0x2000);
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x3f);
        m.or_imm(0x40);
        m.ld_r_r(REG_H, REG_A);
        m.rotulo(&laco);
        m.ld_a_hl_mais();
        m.ld_de_a();
        m.inc_r(REG_E);
        m.dec_r(REG_B);
        m.jr_cond_rotulo(COND_NZ, &laco);
        m.ld_a_mem(BANCO_CODIGO);
        m.ld_mem_a(0x2000);
        m.ei();
        m.dec_de();
        m.ld_a_de();
        m.jr_rotulo(&fim);
    }
    m.rotulo(&generico);
    m.call(ctx.rotina("ler_memoria"));
    m.ld_de_a();
    m.ld_r_r(REG_C, REG_A);
    m.inc_de();
    m.ld_r_r(REG_A, REG_D);
    m.cp_imm(0xc8);
    m.jr_cond_rotulo(COND_NZ, &generico_ok);
    m.ld_r_imm(REG_D, 0xc0);
    m.rotulo(&generico_ok);
    m.inc_hl();
    m.dec_r(REG_B);
    m.ld_r_r(REG_A, REG_C);
    m.jr_cond_rotulo(COND_NZ, &generico);
    m.jr_rotulo(&fim);
    m.rotulo(&fim);
}

/// Emite a fusão: estado residente B=A, C=X, D=Y, E=P. Flags
/// finais do laço: DEC final deu zero, logo N=0 e Z=1; C/V intactos.
fn emitir_lote(m: &mut Montador, ctx: &Contexto, padrao: &PadraoLote) {
    match padrao {
        PadraoLote::PreencherX => {
            m.ld_r_r(REG_A, REG_A6502);
            m.ld_mem_a(TEMP1);
            m.ld_r_r(REG_A, REG_X6502);
            m.call(ctx.rotina("preencher_vram"));
            m.ld_r_imm(REG_X6502, 0);
        }
        PadraoLote::PreencherY => {
            m.ld_r_r(REG_A, REG_A6502);
            m.ld_mem_a(TEMP1);
            m.ld_r_r(REG_A, REG_Y6502);
            m.call(ctx.rotina("preencher_vram"));
            m.ld_r_imm(REG_Y6502, 0);
        }
        PadraoLote::PreencherZp(zp) => {
            m.ld_r_r(REG_A, REG_A6502);
            m.ld_mem_a(TEMP1);
            m.ld_a_mem(RAM_NES + *zp as u16);
            m.call(ctx.rotina("preencher_vram"));
            m.xor_r(REG_A);
            m.ld_mem_a(RAM_NES + *zp as u16);
        }
        PadraoLote::CopiarAbsY(base) => {
            // Y final = Y + X (mod 256), guardado na pilha nativa.
            // DE guarda Y/P residentes e a fonte usa DE: salva os
            // dois ao redor da chamada (o P nao pode ser destruido).
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_r(REG_X6502);
            m.push_af();
            m.push_de();
            // DE = RAM_NES + ((base + Y) & $7FF) (espelho da RAM).
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_imm((base & 0xff) as u8);
            m.ld_r_r(REG_E, REG_A);
            m.ld_r_imm(REG_A, ((base >> 8) & 0x07) as u8);
            let sem_carry = m.rotulo_local("lote_fonte_sem_carry");
            m.jr_cond_rotulo(COND_NC, &sem_carry);
            m.inc_r(REG_A);
            m.rotulo(&sem_carry);
            m.and_imm(0x07);
            m.or_imm(0xc0);
            m.ld_r_r(REG_D, REG_A);
            m.ld_r_r(REG_A, REG_X6502);
            m.call(ctx.rotina("copiar_vram_ram"));
            m.ld_r_r(REG_A6502, REG_A); // último byte copiado
            m.pop_de();
            m.pop_af();
            m.ld_r_r(REG_Y6502, REG_A);
            m.ld_r_imm(REG_X6502, 0);
        }
        PadraoLote::CopiarRamAbsY { fonte, destino, zp } => {
            m.push_de(); // Y/P residentes
            m.ld_a_mem(RAM_NES + *zp as u16);
            m.ld_r_r(REG_B, REG_A); // quantidade (0 = 256)
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_r(REG_B);
            m.ld_mem_a(VIDEO_TEMP2); // Y final
            // HL = destino GBC (espelho da RAM), DE = fonte GBC.
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_imm((destino & 0xff) as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_A, ((destino >> 8) & 0x07) as u8);
            let sem_carry = m.rotulo_local("lote_destino_sem_carry");
            m.jr_cond_rotulo(COND_NC, &sem_carry);
            m.inc_r(REG_A);
            m.rotulo(&sem_carry);
            m.and_imm(0x07);
            m.or_imm(0xc0);
            m.ld_r_r(REG_H, REG_A);
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_imm((fonte & 0xff) as u8);
            m.ld_r_r(REG_E, REG_A);
            m.ld_r_imm(REG_A, ((fonte >> 8) & 0x07) as u8);
            let sem_carry = m.rotulo_local("lote_fonte_sem_carry");
            m.jr_cond_rotulo(COND_NC, &sem_carry);
            m.inc_r(REG_A);
            m.rotulo(&sem_carry);
            m.and_imm(0x07);
            m.or_imm(0xc0);
            m.ld_r_r(REG_D, REG_A);
            m.call(ctx.rotina("copiar_ram"));
            m.ld_r_r(REG_A6502, REG_A); // ultimo byte copiado
            m.pop_de();
            m.ld_a_mem(VIDEO_TEMP2);
            m.ld_r_r(REG_Y6502, REG_A);
            m.xor_r(REG_A);
            m.ld_mem_a(RAM_NES + *zp as u16);
        }
        PadraoLote::PreencherIndY { zp, limite } => {
            m.ld_r_r(REG_A, REG_A6502);
            m.ld_mem_a(TEMP1);
            // HL = ponteiro ($zp) + Y (endereco NES).
            m.ld_a_mem(RAM_NES + *zp as u16);
            m.add_a_r(REG_Y6502);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(RAM_NES + *zp as u16 + 1);
            let sem_carry = m.rotulo_local("lote_ponteiro_sem_carry");
            m.jr_cond_rotulo(COND_NC, &sem_carry);
            m.inc_r(REG_A);
            m.rotulo(&sem_carry);
            m.ld_r_r(REG_H, REG_A);
            // B = limite - Y (0 = 256 voltas).
            m.ld_r_imm(REG_A, *limite);
            m.sub_r(REG_Y6502);
            m.ld_r_r(REG_B, REG_A);
            m.call(ctx.rotina("preencher_ram"));
            m.ld_a_mem(TEMP1);
            m.ld_r_r(REG_A6502, REG_A);
            m.ld_r_imm(REG_Y6502, *limite);
            m.set_r(0, REG_P6502); // C = 1 (CPY final igual)
        }
        PadraoLote::CopiarRomRam {
            fonte,
            destino,
            fonte_x,
            destino_y,
            incrementa_x,
            incrementa_y,
            contagem,
        } => {
            // Salva residentes; B vira a quantidade da rotina.
            m.push_de(); // Y/P
            m.push_bc(); // A/X
            match contagem {
                ContagemLote::DecZp(zp) => {
                    m.ld_a_mem(RAM_NES + *zp as u16);
                }
                ContagemLote::Limite(limite) => {
                    m.ld_r_imm(REG_A, *limite);
                    if *incrementa_x && !*incrementa_y {
                        m.sub_r(REG_X6502);
                    } else {
                        m.sub_r(REG_Y6502);
                    }
                }
            }
            m.ld_r_r(REG_B, REG_A); // quantidade (0 = 256)
            m.push_af(); // quantidade, para os indices finais
            // HL = fonte NES + indice da fonte.
            m.ld_r_r(REG_A, if *fonte_x { REG_X6502 } else { REG_Y6502 });
            m.add_a_imm((*fonte & 0xff) as u8);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_imm(REG_A, (*fonte >> 8) as u8);
            m.adc_a_imm(0);
            m.ld_r_r(REG_H, REG_A);
            // DE = destino GBC espelhado + indice do destino.
            m.ld_r_r(REG_A, if *destino_y { REG_Y6502 } else { REG_X6502 });
            m.add_a_imm((*destino & 0xff) as u8);
            m.ld_r_r(REG_E, REG_A);
            m.ld_r_imm(REG_A, ((*destino >> 8) & 0x07) as u8);
            m.adc_a_imm(0);
            m.and_imm(0x07);
            m.or_imm(0xc0);
            m.ld_r_r(REG_D, REG_A);
            emitir_copiar_rom_ram_inline(m, ctx);
            m.ld_mem_a(TEMP1); // ultimo byte copiado
            m.pop_af();
            m.ld_mem_a(VIDEO_TEMP2); // quantidade
            m.pop_bc();
            m.pop_de();
            m.ld_hl_imm(VIDEO_TEMP2);
            if *incrementa_x {
                m.ld_r_r(REG_A, REG_X6502);
                m.add_a_r(REG_HL);
                m.ld_r_r(REG_X6502, REG_A);
            }
            if *incrementa_y {
                m.ld_r_r(REG_A, REG_Y6502);
                m.add_a_r(REG_HL);
                m.ld_r_r(REG_Y6502, REG_A);
            }
            m.ld_a_mem(TEMP1);
            m.ld_r_r(REG_A6502, REG_A);
            match contagem {
                ContagemLote::DecZp(zp) => {
                    m.xor_r(REG_A);
                    m.ld_mem_a(RAM_NES + *zp as u16);
                }
                ContagemLote::Limite(_) => {
                    m.set_r(0, REG_P6502); // C = 1 (CP final igual)
                }
            }
        }
        PadraoLote::LerJoypads { zp1, zp2 } => {
            // Mesmo efeito dos shims: porta 1 desloca o registrador
            // (ou le o bit travado), porta 2 sempre bit 0. A final
            // $20 (LSR de $40/$41), Y final 0, C = bit7 antigo de
            // $zp2 antes do ultimo ROL.
            let laco = m.rotulo_local("joypads_laco");
            let desloca = m.rotulo_local("joypads_desloca");
            let bit_pronto = m.rotulo_local("joypads_bit");
            let sem_carry = m.rotulo_local("joypads_sem_carry");
            let fim = m.rotulo_local("joypads_fim");
            m.rotulo(&laco);
            m.ld_a_mem(JOYPAD_TRAVA);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_Z, &desloca);
            m.ld_a_mem(JOYPAD_ESTADO);
            m.jr_rotulo(&bit_pronto);
            m.rotulo(&desloca);
            m.ld_a_mem(JOYPAD_DESLOCAMENTO);
            m.ldh_imm_a((TEMP2 & 0xff) as u8);
            m.srl_r(REG_A);
            m.or_imm(0x80);
            m.ld_mem_a(JOYPAD_DESLOCAMENTO);
            m.ldh_a_imm((TEMP2 & 0xff) as u8);
            m.rotulo(&bit_pronto);
            m.and_imm(0x01);
            m.srl_r(REG_A); // carry = bit lido
            m.ld_hl_imm(RAM_NES + *zp1 as u16);
            m.rl_r(REG_HL);
            m.and_r(REG_A); // porta 2: bit 0, carry limpo
            m.ld_hl_imm(RAM_NES + *zp2 as u16);
            m.rl_r(REG_HL);
            m.dec_r(REG_Y6502);
            m.jr_cond_rotulo(COND_NZ, &laco);
            // Carry SM83 = bit7 antigo de $zp2: vira o C do P.
            m.jr_cond_rotulo(COND_NC, &sem_carry);
            m.set_r(0, REG_P6502);
            m.jr_rotulo(&fim);
            m.rotulo(&sem_carry);
            m.res_r(0, REG_P6502);
            m.rotulo(&fim);
            m.ld_r_imm(REG_A6502, 0x20);
        }
    }
    m.res_r(7, REG_P6502); // N = 0
    m.set_r(1, REG_P6502); // Z = 1
}


/// Rede neural local (etapa 10): ranqueia blocos da IR como
/// candidatos a fusao em lote e passa as propostas pela porta de
/// prova deterministica (o reconhecedor de padrao). A rede so
/// ordena tentativas no PC; quem aprova e a prova, e a ROM nao
/// muda por causa dela — as fusoes provadas ja sao deterministicas.
/// Desligada por padrao no perfil ate provar ganho real de tempo
/// de conversao ou de precisao de ranking em exemplos reais.
fn relatorio_rede_neural(
    blocos: &[BlocoSemantico],
    analise: &Analise,
    trace: Option<(&Trace, u64)>,
) -> String {
    use rede_neural::{
        passar_pela_porta, Candidato, Caracteristicas, ConfigTreino, ExemploRotulado,
        RedeNeural, TipoOtimizacao,
    };
    let inicio = std::time::Instant::now();
    let mut candidatos = Vec::with_capacity(blocos.len());
    let mut exemplos = Vec::with_capacity(blocos.len());
    for bloco in blocos {
        let frequencia = trace
            .map(|(trace, quadros)| {
                trace
                    .contagem
                    .get(&bloco.inicio)
                    .copied()
                    .unwrap_or(0) as f64
                    / quadros.max(1) as f64
            })
            .unwrap_or(0.0);
        let efeitos = bloco
            .nos
            .iter()
            .filter(|no| no.efeito != EfeitoClassificado::Nenhum)
            .count() as f64;
        let dinamicos = bloco
            .nos
            .iter()
            .filter(|no| no.efeito == EfeitoClassificado::AcessoDinamico)
            .count() as f64;
        let candidato = Candidato {
            id: bloco.inicio as u64,
            tipo: TipoOtimizacao::Fusao,
            caracteristicas: Caracteristicas {
                tamanho: bloco.nos.len() as f64,
                efeitos_colaterais: efeitos,
                acessos_dinamicos: dinamicos,
                custo_estimado: bloco.nos.len() as f64 * 120.0,
                frequencia_trace: frequencia,
                registradores_vivos: 3.0,
                ramificacoes: 1.0,
            },
        };
        // Rotulo medido pela prova: bloco que a fusao reconhece
        // economiza ~600 T por execucao do laco; os demais, zero.
        let ganho = if reconhecer_lote(bloco, analise).is_some() {
            frequencia.max(1.0) * 600.0
        } else {
            0.0
        };
        candidatos.push(candidato);
        exemplos.push(ExemploRotulado {
            candidato,
            ganho_medido: ganho,
        });
    }
    let config = ConfigTreino {
        epocas: 40,
        ..ConfigTreino::default()
    };
    let (rede, treino) = match RedeNeural::treinar(&exemplos, &config) {
        Ok(par) => par,
        Err(erro) => return format!("rede neural local: treino recusado ({erro:?})"),
    };
    let propostas = rede.propor_ordenado(&candidatos);
    let por_id: BTreeMap<u64, &BlocoSemantico> =
        blocos.iter().map(|b| (b.inicio as u64, b)).collect();
    let resultado = passar_pela_porta(&propostas, |proposta| {
        let bloco = por_id[&proposta.candidato().id];
        if reconhecer_lote(bloco, analise).is_some() {
            Ok(())
        } else {
            Err("padrao de lote nao provado neste bloco".to_string())
        }
    });
    let aprovados: Vec<String> = resultado
        .aprovadas
        .iter()
        .map(|a| format!("${:04X}", a.candidato().id))
        .collect();
    let classificador = rede_neural::relatorio_classificador_etapa12();
    format!(
        "rede neural local (desempenho.rede_neural = sim): {} candidatos, treino em {:.2?} (EQM final {:.0}), porta de prova aprovou {} ({}) e rejeitou {}; classificador de padroes etapa 12: corpus {} treino + {} held-out por familia, precisao held-out {:.1}% contra {:.1}% da regra deterministica ({} epocas); ganho de velocidade/tempo de conversao medido: zero (a rede so ordena/classifica no PC, a ROM nao muda por ela e o treino custa tempo); defeitos reais localizados/corrigidos pela rede nesta etapa: 0 (HUD/buracos/progressao foram achados por oraculo/video e provados por diferencial); desligada por padrao",
        candidatos.len(),
        inicio.elapsed(),
        treino.eqm_final,
        resultado.aprovadas.len(),
        aprovados.join(", "),
        resultado.rejeitadas.len(),
        classificador.treino,
        classificador.held_out,
        classificador.precisao_held_out * 100.0,
        classificador.precisao_regra_held_out * 100.0,
        classificador.epocas
    )
}


/// Espera do sprite 0 (etapa 11, equivalência nativa): o laço de
/// polling `LDA $2002; AND #$40; BNE/BEQ` é sincronização de
/// apresentação do split — no GBC quem faz o split é a camada
/// Window com corte por STAT, não a CPU girando. Girar até a fase
/// amarra a lógica ao VBlank de 59,73 Hz, satura a fila de NMI na
/// fase cara e produz lentidão, som falhado e controle demorado.
/// O rebaixamento faz uma leitura real de $2002 (efeitos: limpa o
/// latch de escrita e o bit de VBlank) e sai com o mesmo estado de
/// uma saída real do laço: esperar limpar sai com A=0, Z=1, N=0;
/// esperar setar sai com A=$40, Z=0, N=0. C/V intactos nos dois.
/// As escritas seguintes (máscara, rolagem, endereço VRAM) são
/// sombreadas e aplicadas na apresentação, como já eram.
enum PadraoEsperaSprite0 {
    Limpar,
    Setar,
}

fn reconhecer_espera_sprite0(
    bloco: &BlocoSemantico,
    analise: &Analise,
) -> Option<PadraoEsperaSprite0> {
    if bloco.nos[1..]
        .iter()
        .any(|no| analise.alvos.contains(&no.identidade()))
    {
        return None;
    }
    let ops: Vec<Operacao> = bloco.nos.iter().map(|no| no.operacao).collect();
    match ops.as_slice() {
        [
            Operacao::Carregar(Registrador::A, Fonte::Absoluto(0x2002)),
            Operacao::ELogico(Fonte::Imediato(0x40)),
            Operacao::DesviarSe { condicao, destino },
        ] => {
            // Esperar limpar: desvia de volta para a própria cabeça
            // enquanto o bit está setado. Esperar setar: desvia de
            // volta (cabeça própria ou do contador de timeout)
            // enquanto o bit está limpo.
            if *condicao == Condicao::Diferente && *destino == bloco.inicio {
                Some(PadraoEsperaSprite0::Limpar)
            } else if *condicao == Condicao::Igual {
                Some(PadraoEsperaSprite0::Setar)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn emitir_espera_sprite0(m: &mut Montador, ctx: &Contexto, padrao: &PadraoEsperaSprite0) {
    // Uma leitura real de $2002 pelo shim (preserva BC/DE).
    m.call(ctx.shim("ler_estado_ppu"));
    match padrao {
        PadraoEsperaSprite0::Limpar => {
            m.ld_r_imm(REG_A6502, 0);
            m.res_r(7, REG_P6502); // N = 0
            m.set_r(1, REG_P6502); // Z = 1
        }
        PadraoEsperaSprite0::Setar => {
            m.ld_r_imm(REG_A6502, 0x40);
            m.res_r(7, REG_P6502); // N = 0
            m.res_r(1, REG_P6502); // Z = 0
        }
    }
}

/// Fusões de laços quentes multi-bloco (protótipo etapa 11): o
/// reconhecedor de lote existente só enxerga um bloco; os dois laços
/// mais caros da partida do Antarctic Adventure atravessam blocos
/// (cabeça + desvio de volta; metasprite com bloco do meio, saída e
/// bloco do tile zero). A fusão é emitida na cabeça: guarda em tempo
/// de execução, laço SM83 enxuto com uma única troca de banco WRAM
/// (a PRG de 16 KiB mora na WRAM) e salto para a saída; se a guarda
/// falhar, cai para a emissão original da cabeça, que segue para os
/// blocos originais intactos (entrada pelo meio continua original).
///
/// Equivalência (estado final exato, conferido pelo exemplo
/// `fusao_equivalencia` contra a emissão sem fusão, caso a caso):
/// - Cópia ROM→RAM: A = último byte, X/Y avançam n (mod 256),
///   contador zp = 0, N=0/Z=1 (DEC final), C/V/I/D intactos, S e
///   pilha emulada intactos salvo os bytes que o próprio destino
///   escreveria. Guarda: X e Y não viram durante o laço
///   (X+n<=256 e Y+n<=256, com n=0 valendo 256 e exigindo X=Y=0);
///   prova estática: fonte num único trecho de 4 KiB da WRAM,
///   destino acima do contador e sem cruzar o espelho de 2 KiB.
/// - Metasprite: Y = limite, X avança 2*(limite-Y), A = último ADC,
///   N=0/Z=1/C=1 (CPY final), V = overflow do último ADC, demais
///   flags intactas, tile zero zera o byte 0 como o original.
///   Guardas: Y<limite com a mesma paridade, X sem virar, ponteiro
///   ($zp),Y dentro do mesmo trecho de 4 KiB da fonte (uma troca de
///   banco serve fonte e dados) sem cruzar o trecho. Y=limite cai
///   no original de propósito: o laço é do-while e executaria
///   127 voltas até Y virar de volta ao limite.
/// Sem `di` longo: a ISR de VBlank salva/restaura AF/BC/DE/HL, o
/// banco WRAM (SVBK) e TEMP2/TEMP3, e a de STAT só toca AF salvo;
/// por isso o rascunho da fusão é só TEMP2/TEMP3 + registradores e
/// os somandos $zp são relidos da RAM do NES a cada volta. A troca
/// de banco é uma por laço (ida e volta), não uma por byte.
#[derive(Clone, Copy)]
enum Fusao {
    Copia {
        fonte: u16,
        destino: u16,
        zp: u8,
        saida: u16,
    },
    Metasprite {
        fonte: u16,
        destino: u16,
        zp_ponteiro: u8,
        zp_soma0: u8,
        zp_soma1: u8,
        limite_y: u8,
        saida: u16,
    },
    /// Preencher ($zp),Y com passo: cabeca CPY #limite/BEQ saida,
    /// corpo STA ($zp),Y + INY*passo + JMP cabeca (etapa 11).
    PreencherStride {
        zp: u8,
        limite: u8,
        passo: u8,
        saida: u16,
    },
    /// Copia ROM->($zp),Y de 4 bytes por volta com ADC nas
    /// pontas (etapa 11): bloco unico desenrolado, CPY/BNE.
    CopiaIndireta4 {
        fonte: u16,
        zp_destino: u8,
        zp_soma0: u8,
        zp_soma1: u8,
        limite: u8,
        saida: u16,
    },
}

/// Nenhuma entrada externa pelo meio do laço fundido: sucessor de
/// bloco de fora só pode mirar a cabeça, e nenhum nó interno (que
/// não seja início de bloco envolvido) pode ser alvo conhecido.
fn sem_entrada_externa(
    blocos: &[BlocoSemantico],
    analise: &Analise,
    envolvidos: &[&BlocoSemantico],
    cabeca: Identidade,
) -> bool {
    let ids: BTreeSet<Identidade> = envolvidos.iter().map(|b| b.identidade()).collect();
    for bloco in blocos {
        if ids.contains(&bloco.identidade()) {
            continue;
        }
        if bloco
            .sucessores
            .iter()
            .any(|(_, sucessor)| ids.contains(sucessor) && *sucessor != cabeca)
        {
            return false;
        }
    }
    envolvidos.iter().all(|bloco| {
        bloco.nos[1..]
            .iter()
            .all(|no| !analise.alvos.contains(&no.identidade()))
    })
}

fn detectar_fusoes(
    blocos: &[BlocoSemantico],
    analise: &Analise,
    rom_em_wram: bool,
) -> BTreeMap<u16, Fusao> {
    let mut fusoes = BTreeMap::new();
    if !rom_em_wram {
        return fusoes;
    }
    // Interruptor de medição/equivalência (mesmo espírito de
    // NES2GBC_EXCLUIR_SIMPLES): NES2GBC_FUSOES=nenhuma|copia|metasprite (as de etapa 11 acompanham metasprite).
    let filtro = std::env::var("NES2GBC_FUSOES").unwrap_or_default();
    let quer_copia = filtro.is_empty() || filtro == "copia" || filtro == "ambas";
    let quer_metasprite = filtro.is_empty() || filtro == "metasprite" || filtro == "ambas";
    let por_inicio: BTreeMap<u16, &BlocoSemantico> =
        blocos.iter().map(|b| (b.inicio, b)).collect();
    let ops = |bloco: &BlocoSemantico| -> Vec<Operacao> {
        bloco.nos.iter().map(|no| no.operacao).collect()
    };
    for bloco in blocos {
        // --- Cópia ROM→RAM com folha INX/INY/DEC $zp ---
        if quer_copia {
            if let [
                Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte)),
                Operacao::Armazenar(Registrador::A, Destino::AbsolutoY(destino)),
                Operacao::Chamar(folha),
            ] = ops(bloco).as_slice()
            {
                let destino_off = destino & 0x07ff;
                let estatico_ok = *fonte >= 0x8000
                    && (fonte & 0x0fff) <= 0x0f00
                    && *destino < 0x2000
                    && destino_off <= 0x0600;
                if estatico_ok {
                    if let (Some(bloco_folha), Some(bloco_desvio)) = (
                        por_inicio.get(folha),
                        por_inicio.get(&bloco.nos[2].seguinte()),
                    ) {
                        let zp = match ops(bloco_folha).as_slice() {
                            [
                                Operacao::IncrementarRegistrador(Registrador::X),
                                Operacao::IncrementarRegistrador(Registrador::Y),
                                Operacao::DecrementarMemoria(Destino::PaginaZero(zp)),
                                Operacao::Retornar,
                            ] => Some(*zp),
                            _ => None,
                        };
                        let saida = match ops(bloco_desvio).as_slice() {
                            [Operacao::DesviarSe {
                                condicao: Condicao::Diferente,
                                destino: volta,
                            }] if *volta == bloco.inicio => {
                                Some(bloco_desvio.nos[0].seguinte())
                            }
                            _ => None,
                        };
                        if let (Some(zp), Some(saida)) = (zp, saida) {
                            if destino_off > zp as u16
                                && sem_entrada_externa(
                                    blocos,
                                    analise,
                                    &[bloco, bloco_desvio],
                                    bloco.identidade(),
                                )
                            {
                                fusoes.insert(
                                    bloco.inicio,
                                    Fusao::Copia {
                                        fonte: *fonte,
                                        destino: *destino,
                                        zp,
                                        saida,
                                    },
                                );
                                continue;
                            }
                        }
                    }
                }
            }
        }
        // --- Metasprite: 4 bytes por volta, tile zero zera o byte 0 ---
        if quer_metasprite {
            if let [
                Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte)),
                Operacao::LimparCarry,
                Operacao::SomarComCarry(Fonte::PaginaZero(zp_soma0)),
                Operacao::Armazenar(Registrador::A, Destino::AbsolutoX(destino)),
                Operacao::IncrementarRegistrador(Registrador::X),
                Operacao::Carregar(Registrador::A, Fonte::IndiretoY(zp_ponteiro)),
                Operacao::Armazenar(Registrador::A, Destino::AbsolutoX(destino2)),
                Operacao::DesviarSe {
                    condicao: Condicao::Igual,
                    destino: bloco_zero_inicio,
                },
            ] = ops(bloco).as_slice()
            {
                let destino_off = destino & 0x07ff;
                let estatico_ok = *fonte >= 0x8000
                    && (fonte & 0x0fff) <= 0x0f00
                    && *destino < 0x2000
                    && destino == destino2
                    && destino_off <= 0x0700
                    && destino_off > *zp_ponteiro as u16 + 1
                    && destino_off > *zp_soma0 as u16;
                if estatico_ok {
                    if let (Some(meio), Some(zero)) = (
                        por_inicio.get(&bloco.nos[7].seguinte()),
                        por_inicio.get(bloco_zero_inicio),
                    ) {
                        let meio_ok = match ops(meio).as_slice() {
                            [
                                Operacao::IncrementarRegistrador(Registrador::X),
                                Operacao::IncrementarRegistrador(Registrador::Y),
                                Operacao::Carregar(
                                    Registrador::A,
                                    Fonte::IndiretoY(zp_ptr2),
                                ),
                                Operacao::Armazenar(
                                    Registrador::A,
                                    Destino::AbsolutoX(destino3),
                                ),
                                Operacao::IncrementarRegistrador(Registrador::X),
                                Operacao::Carregar(
                                    Registrador::A,
                                    Fonte::AbsolutoX(fonte2),
                                ),
                                Operacao::LimparCarry,
                                Operacao::SomarComCarry(Fonte::PaginaZero(zp_soma1)),
                                Operacao::Armazenar(
                                    Registrador::A,
                                    Destino::AbsolutoX(destino4),
                                ),
                                Operacao::IncrementarRegistrador(Registrador::X),
                                Operacao::IncrementarRegistrador(Registrador::Y),
                                Operacao::Comparar(
                                    Registrador::Y,
                                    Fonte::Imediato(limite_y),
                                ),
                                Operacao::DesviarSe {
                                    condicao: Condicao::Diferente,
                                    destino: volta,
                                },
                            ] if zp_ptr2 == zp_ponteiro
                                && destino3 == destino
                                && destino4 == destino
                                && fonte2 == fonte
                                && *volta == bloco.inicio
                                && *limite_y >= 2
                                && *limite_y <= 0x80
                                && limite_y % 2 == 0
                                && destino_off > *zp_soma1 as u16 =>
                            {
                                Some((*zp_soma1, *limite_y))
                            }
                            _ => None,
                        };
                        let zero_ok = matches!(
                            ops(zero).as_slice(),
                            [
                                Operacao::DecrementarRegistrador(Registrador::X),
                                Operacao::Carregar(
                                    Registrador::A,
                                    Fonte::Imediato(0)
                                ),
                                Operacao::Armazenar(
                                    Registrador::A,
                                    Destino::AbsolutoX(destino5)
                                ),
                                Operacao::IncrementarRegistrador(Registrador::X),
                                Operacao::Saltar(alvo),
                            ] if destino5 == destino && *alvo == meio.inicio
                        );
                        let bloco_saida = por_inicio.get(&meio.nos[12].seguinte());
                        let saida = bloco_saida.and_then(|bloco_saida| {
                            match ops(bloco_saida).as_slice() {
                                [Operacao::DesviarSe {
                                    condicao: Condicao::Igual,
                                    destino: saida,
                                }] if bloco_saida.nos[0].seguinte() == zero.inicio => {
                                    Some((*saida, bloco_saida))
                                }
                                _ => None,
                            }
                        });
                        if let (Some((zp_soma1, limite_y)), true, Some((saida, bloco_saida))) =
                            (meio_ok, zero_ok, saida)
                        {
                            if sem_entrada_externa(
                                blocos,
                                analise,
                                &[bloco, meio, zero, bloco_saida],
                                bloco.identidade(),
                            ) {
                                fusoes.insert(
                                    bloco.inicio,
                                    Fusao::Metasprite {
                                        fonte: *fonte,
                                        destino: *destino,
                                        zp_ponteiro: *zp_ponteiro,
                                        zp_soma0: *zp_soma0,
                                        zp_soma1,
                                        limite_y,
                                        saida,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
        // --- Preencher indireto com passo (cabeca + corpo) ---
        if quer_metasprite && !fusoes.contains_key(&bloco.inicio) {
            if let [
                Operacao::Comparar(Registrador::Y, Fonte::Imediato(limite)),
                Operacao::DesviarSe {
                    condicao: Condicao::Igual,
                    destino: saida,
                },
            ] = ops(bloco).as_slice()
            {
                if *limite >= 1 {
                    if let Some(corpo) = por_inicio.get(&bloco.nos[1].seguinte()) {
                        let corpo_ops = ops(corpo);
                        let passo = corpo_ops.len().saturating_sub(2);
                        let corpo_ok = passo >= 1
                            && passo <= 8
                            && matches!(
                                corpo_ops.first(),
                                Some(Operacao::Armazenar(
                                    Registrador::A,
                                    Destino::IndiretoY(_)
                                ))
                            )
                            && corpo_ops[1..1 + passo].iter().all(|op| {
                                *op == Operacao::IncrementarRegistrador(Registrador::Y)
                            })
                            && matches!(
                                corpo_ops.last(),
                                Some(Operacao::Saltar(alvo)) if *alvo == bloco.inicio
                            );
                        if corpo_ok {
                            if let Some(Operacao::Armazenar(
                                Registrador::A,
                                Destino::IndiretoY(zp),
                            )) = corpo_ops.first()
                            {
                                if sem_entrada_externa(
                                    blocos,
                                    analise,
                                    &[bloco, corpo],
                                    bloco.identidade(),
                                ) {
                                    fusoes.insert(
                                        bloco.inicio,
                                        Fusao::PreencherStride {
                                            zp: *zp,
                                            limite: *limite,
                                            passo: passo as u8,
                                            saida: *saida,
                                        },
                                    );
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
        }
        // --- Copia indireta de 4 bytes por volta (bloco unico) ---
        if quer_metasprite && !fusoes.contains_key(&bloco.inicio) {
            let bloco_ops = ops(bloco);
            if bloco_ops.len() == 22 {
                let padrao = match bloco_ops.as_slice() {
                    [
                        Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte)),
                        Operacao::LimparCarry,
                        Operacao::SomarComCarry(Fonte::PaginaZero(zp_soma0)),
                        Operacao::Armazenar(Registrador::A, Destino::IndiretoY(zp_destino)),
                        Operacao::IncrementarRegistrador(Registrador::Y),
                        Operacao::IncrementarRegistrador(Registrador::X),
                        Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte2)),
                        Operacao::Armazenar(Registrador::A, Destino::IndiretoY(zp2)),
                        Operacao::IncrementarRegistrador(Registrador::Y),
                        Operacao::IncrementarRegistrador(Registrador::X),
                        Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte3)),
                        Operacao::Armazenar(Registrador::A, Destino::IndiretoY(zp3)),
                        Operacao::IncrementarRegistrador(Registrador::Y),
                        Operacao::IncrementarRegistrador(Registrador::X),
                        Operacao::Carregar(Registrador::A, Fonte::AbsolutoX(fonte4)),
                        Operacao::LimparCarry,
                        Operacao::SomarComCarry(Fonte::PaginaZero(zp_soma1)),
                        Operacao::Armazenar(Registrador::A, Destino::IndiretoY(zp4)),
                        Operacao::IncrementarRegistrador(Registrador::Y),
                        Operacao::IncrementarRegistrador(Registrador::X),
                        Operacao::Comparar(Registrador::Y, Fonte::Imediato(limite)),
                        Operacao::DesviarSe {
                            condicao: Condicao::Diferente,
                            destino: volta,
                        },
                    ] if fonte == fonte2
                        && fonte == fonte3
                        && fonte == fonte4
                        && zp_destino == zp2
                        && zp_destino == zp3
                        && zp_destino == zp4
                        && *volta == bloco.inicio
                        && *fonte >= 0x8000
                        && (fonte & 0x0fff) <= 0x0f00
                        && *limite >= 4
                        && limite % 4 == 0 =>
                    {
                        Some((*fonte, *zp_destino, *zp_soma0, *zp_soma1, *limite))
                    }
                    _ => None,
                };
                if let Some((fonte, zp_destino, zp_soma0, zp_soma1, limite)) = padrao {
                    if sem_entrada_externa(blocos, analise, &[bloco], bloco.identidade()) {
                        fusoes.insert(
                            bloco.inicio,
                            Fusao::CopiaIndireta4 {
                                fonte,
                                zp_destino,
                                zp_soma0,
                                zp_soma1,
                                limite,
                                saida: bloco.nos[21].seguinte(),
                            },
                        );
                    }
                }
            }
        }
    }
    fusoes
}

/// Emite a fusão na cabeça do laço; devolve os endereços de mapa dos
/// nós da cabeça (todos na entrada, como o lote: a fronteira de NMI
/// só entrega na cabeça e nenhum alvo conhecido mira o meio).
fn emitir_fusao(
    m: &mut Montador,
    ctx: &Contexto,
    bloco: &BlocoSemantico,
    analise: &Analise,
    indice_global: usize,
    fusao: &Fusao,
    inicio_bloco: u16,
) -> Vec<u16> {
    let original = m.rotulo_local("fusao_original");
    match *fusao {
        Fusao::Copia {
            fonte,
            destino,
            zp,
            saida,
        } => {
            let n_ok = m.rotulo_local("copia_n_ok");
            let x_ok = m.rotulo_local("copia_x_ok");
            let guarda_ok = m.rotulo_local("copia_guarda_ok");
            let sem_carry_fonte = m.rotulo_local("copia_fonte_sem_carry");
            let sem_carry_destino = m.rotulo_local("copia_destino_sem_carry");
            let laco = m.rotulo_local("copia_laco");
            // Guarda: n = contador (0 = 256); X+n<=256 e Y+n<=256.
            m.ld_a_mem(RAM_NES + zp as u16);
            m.ld_mem_a(TEMP2);
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_NZ, &n_ok);
            m.ld_r_r(REG_A, REG_X6502);
            m.or_r(REG_Y6502);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.jr_rotulo(&guarda_ok);
            m.rotulo(&n_ok);
            m.add_a_r(REG_X6502);
            m.jr_cond_rotulo(COND_NC, &x_ok);
            m.or_r(REG_A);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.rotulo(&x_ok);
            m.ld_a_mem(TEMP2);
            m.add_a_r(REG_Y6502);
            m.jr_cond_rotulo(COND_NC, &guarda_ok);
            m.or_r(REG_A);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.rotulo(&guarda_ok);
            m.push_bc();
            m.push_de();
            // HL = fonte na WRAM + X; DE = destino na RAM + Y.
            m.ld_hl_imm(0xd000 | (fonte & 0x0fff));
            m.ld_r_r(REG_A, REG_X6502);
            m.add_a_r(REG_L);
            m.ld_r_r(REG_L, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_fonte);
            m.inc_r(REG_H);
            m.rotulo(&sem_carry_fonte);
            m.ld_r_r(REG_A, REG_Y6502);
            m.ld_de_imm(RAM_NES | (destino & 0x07ff));
            m.add_a_r(REG_E);
            m.ld_r_r(REG_E, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_destino);
            m.inc_r(REG_D);
            m.rotulo(&sem_carry_destino);
            m.ld_a_mem(TEMP2);
            m.ld_r_r(REG_B, REG_A); // contador (0 = 256)
            // Uma troca de banco WRAM por laço.
            m.ld_r_imm(REG_A, banco_rom(ctx, fonte));
            m.ldh_imm_a(0x70);
            m.rotulo(&laco);
            m.ld_a_hl_mais();
            m.ld_de_a();
            m.inc_de();
            m.dec_r(REG_B);
            m.jr_cond_rotulo(COND_NZ, &laco);
            m.ld_mem_a(TEMP3); // último byte = A final
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x70);
            m.pop_de();
            m.pop_bc();
            m.ld_a_mem(TEMP3);
            m.ld_r_r(REG_A6502, REG_A);
            m.ld_a_mem(TEMP2);
            m.add_a_r(REG_X6502);
            m.ld_r_r(REG_X6502, REG_A);
            m.ld_a_mem(TEMP2);
            m.add_a_r(REG_Y6502);
            m.ld_r_r(REG_Y6502, REG_A);
            m.xor_r(REG_A);
            m.ld_mem_a(RAM_NES + zp as u16);
            m.res_r(7, REG_P6502); // N = 0 (DEC final)
            m.set_r(1, REG_P6502); // Z = 1
            saltar_para(m, ctx, bloco.identidade(), saida);
        }
        Fusao::Metasprite {
            fonte,
            destino,
            zp_ponteiro,
            zp_soma0,
            zp_soma1,
            limite_y,
            saida,
        } => {
            let x_ok = m.rotulo_local("meta_x_ok");
            let ponteiro_ok = m.rotulo_local("meta_ponteiro_ok");
            let sem_carry_fonte = m.rotulo_local("meta_fonte_sem_carry");
            let sem_carry_dados = m.rotulo_local("meta_dados_sem_carry");
            let dados_pronto = m.rotulo_local("meta_dados_pronto");
            let sem_carry_destino = m.rotulo_local("meta_destino_sem_carry");
            let laco = m.rotulo_local("meta_laco");
            let tile_ok = m.rotulo_local("meta_tile_ok");
            let atributo = m.rotulo_local("meta_atributo");
            let sem_overflow = m.rotulo_local("meta_sem_overflow");
            let overflow_pronto = m.rotulo_local("meta_overflow_pronto");
            // Guardas: Y<limite, paridade igual (limite par),
            // X+2*(limite-Y)<=256, ponteiro no mesmo trecho da fonte.
            m.ld_r_r(REG_A, REG_Y6502);
            m.cp_imm(limite_y);
            m.jp_cond_rotulo(COND_NC, &original);
            m.and_imm(1);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.ld_r_r(REG_A, REG_Y6502);
            m.add_a_r(REG_A);
            m.add_a_imm((256u16 - 2 * limite_y as u16) as u8);
            m.jr_cond_rotulo(COND_C, &x_ok);
            m.cp_r(REG_X6502);
            m.jp_cond_rotulo(COND_C, &original);
            m.rotulo(&x_ok);
            m.ld_a_mem(RAM_NES + zp_ponteiro as u16 + 1);
            m.cp_imm(0x80);
            m.jp_cond_rotulo(COND_C, &original);
            m.and_imm(0x30);
            m.cp_imm(((fonte >> 8) & 0x30) as u8);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.ld_a_mem(RAM_NES + zp_ponteiro as u16 + 1);
            m.and_imm(0x0f);
            m.cp_imm(0x0f);
            m.jr_cond_rotulo(COND_NZ, &ponteiro_ok);
            m.ld_a_mem(RAM_NES + zp_ponteiro as u16);
            m.cp_imm((257u16 - limite_y as u16) as u8);
            m.jp_cond_rotulo(COND_NC, &original);
            m.rotulo(&ponteiro_ok);
            // Voltas = (limite-Y)/2 (>= 1 pela guarda).
            m.ld_r_imm(REG_A, limite_y);
            m.sub_r(REG_Y6502);
            m.srl_r(REG_A);
            m.ld_mem_a(TEMP2);
            m.ld_r_r(REG_A, REG_X6502);
            m.ld_mem_a(TEMP3); // X inicial (C vira ponteiro de dados)
            m.push_bc();
            m.push_de();
            // HL = fonte na WRAM + X.
            m.ld_hl_imm(0xd000 | (fonte & 0x0fff));
            m.ld_a_mem(TEMP3);
            m.add_a_r(REG_L);
            m.ld_r_r(REG_L, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_fonte);
            m.inc_r(REG_H);
            m.rotulo(&sem_carry_fonte);
            // BC = dados na WRAM + Y (mesmo trecho/banco da fonte).
            m.ld_a_mem(RAM_NES + zp_ponteiro as u16);
            m.add_a_r(REG_Y6502);
            m.ld_r_r(REG_C, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_dados);
            m.ld_a_mem(RAM_NES + zp_ponteiro as u16 + 1);
            m.and_imm(0x0f);
            m.or_imm(0xd0);
            m.inc_r(REG_A);
            m.ld_r_r(REG_B, REG_A);
            m.jr_rotulo(&dados_pronto);
            m.rotulo(&sem_carry_dados);
            m.ld_a_mem(RAM_NES + zp_ponteiro as u16 + 1);
            m.and_imm(0x0f);
            m.or_imm(0xd0);
            m.ld_r_r(REG_B, REG_A);
            m.rotulo(&dados_pronto);
            // DE = destino na RAM + X.
            m.ld_a_mem(TEMP3);
            m.ld_de_imm(RAM_NES | (destino & 0x07ff));
            m.add_a_r(REG_E);
            m.ld_r_r(REG_E, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_destino);
            m.inc_r(REG_D);
            m.rotulo(&sem_carry_destino);
            // Uma troca de banco WRAM por laço (fonte e dados).
            m.ld_r_imm(REG_A, banco_rom(ctx, fonte));
            m.ldh_imm_a(0x70);
            m.rotulo(&laco);
            // Byte 0: fonte[X] + $zp_soma0.
            m.ld_a_mem(RAM_NES + zp_soma0 as u16);
            m.add_a_r(REG_HL);
            m.inc_hl();
            m.ld_de_a();
            m.inc_de();
            // Byte 1: tile; zero zera também o byte 0.
            m.ld_a_bc();
            m.inc_bc();
            m.or_r(REG_A);
            m.jr_cond_rotulo(COND_NZ, &tile_ok);
            m.dec_de();
            m.xor_r(REG_A);
            m.ld_de_a();
            m.inc_de();
            m.ld_de_a();
            m.inc_de();
            m.jr_rotulo(&atributo);
            m.rotulo(&tile_ok);
            m.ld_de_a();
            m.inc_de();
            m.rotulo(&atributo);
            m.inc_hl(); // pula fonte[X+1]
            // Byte 2: atributo.
            m.ld_a_bc();
            m.inc_bc();
            m.ld_de_a();
            m.inc_de();
            m.inc_hl(); // pula fonte[X+2]
            // Byte 3: fonte[X+3] + $zp_soma1 (= A final na última).
            m.ld_a_mem(RAM_NES + zp_soma1 as u16);
            m.add_a_r(REG_HL);
            m.inc_hl();
            m.ld_de_a();
            m.inc_de();
            m.ld_mem_a(TEMP3);
            m.ld_a_mem(TEMP2);
            m.dec_r(REG_A);
            m.ld_mem_a(TEMP2);
            m.jr_cond_rotulo(COND_NZ, &laco);
            // X final pelo byte baixo do destino; último fonte[X+3]
            // guardado para o overflow do ADC final.
            m.ld_r_r(REG_A, REG_E);
            m.sub_imm(destino as u8);
            m.ld_r_r(REG_B, REG_A);
            m.dec_hl();
            m.ld_r_r(REG_A, REG_HL);
            m.ld_mem_a(TEMP2);
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x70);
            m.pop_de(); // Y/P residentes (A/X são sobrescritos)
            m.inc_sp();
            m.inc_sp(); // descarta o BC empilhado
            m.ld_r_r(REG_X6502, REG_B);
            m.ld_a_mem(TEMP3);
            m.ld_r_r(REG_A6502, REG_A);
            m.ld_r_imm(REG_Y6502, limite_y);
            m.res_r(7, REG_P6502); // N = 0 (CPY final)
            m.set_r(1, REG_P6502); // Z = 1
            m.set_r(0, REG_P6502); // C = 1 (Y == limite)
            // V do último ADC: ~(fonte^soma1) & (fonte^resultado).
            m.ld_a_mem(RAM_NES + zp_soma1 as u16);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(TEMP2);
            m.xor_r(REG_L);
            m.cpl();
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(TEMP3);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP2);
            m.xor_r(REG_H);
            m.and_r(REG_L);
            m.and_imm(0x80);
            m.jr_cond_rotulo(COND_Z, &sem_overflow);
            m.set_r(6, REG_P6502);
            m.jr_rotulo(&overflow_pronto);
            m.rotulo(&sem_overflow);
            m.res_r(6, REG_P6502);
            m.rotulo(&overflow_pronto);
            saltar_para(m, ctx, bloco.identidade(), saida);
        }
        Fusao::PreencherStride {
            zp,
            limite,
            passo,
            saida,
        } => {
            // Guardas: Y<limite, (limite-Y)%passo==0, ponteiro na
            // RAM espelhada ou SRAM sem cruzar o espelho/janela e
            // sem sobrescrever o proprio ponteiro zp. Fora disso,
            // o original (que relê o ponteiro a cada volta).
            let mod_laco = m.rotulo_local("stride_mod");
            let mod_fim = m.rotulo_local("stride_mod_fim");
            let ram = m.rotulo_local("stride_ram");
            let sram = m.rotulo_local("stride_sram");
            let pagina0 = m.rotulo_local("stride_pagina0");
            let seguro = m.rotulo_local("stride_seguro");
            let hl_pronto = m.rotulo_local("stride_hl_pronto");
            let sem_carry = m.rotulo_local("stride_sem_carry");
            let laco = m.rotulo_local("stride_laco");
            m.ld_r_imm(REG_A, limite);
            m.sub_r(REG_Y6502);
            m.jp_cond_rotulo(COND_C, &original);
            m.jp_cond_rotulo(COND_Z, &original);
            m.ld_mem_a(TEMP2); // diferenca restante
            m.xor_r(REG_A);
            m.ld_mem_a(TEMP3); // voltas
            m.rotulo(&mod_laco);
            m.ld_a_mem(TEMP2);
            m.sub_imm(passo);
            m.jr_cond_rotulo(COND_C, &mod_fim);
            m.ld_mem_a(TEMP2);
            m.ld_a_mem(TEMP3);
            m.inc_r(REG_A);
            m.ld_mem_a(TEMP3);
            m.jr_rotulo(&mod_laco);
            m.rotulo(&mod_fim);
            m.ld_a_mem(TEMP2);
            m.or_r(REG_A);
            m.jp_cond_rotulo(COND_NZ, &original);
            // Ponteiro: hi decide RAM (<$20) ou SRAM ($60-$7F).
            m.ld_a_mem(RAM_NES + zp as u16 + 1);
            m.cp_imm(0x20);
            m.jr_cond_rotulo(COND_C, &ram);
            m.cp_imm(0x60);
            m.jp_cond_rotulo(COND_C, &original);
            m.cp_imm(0x80);
            m.jp_cond_rotulo(COND_NC, &original);
            m.jr_rotulo(&sram);
            m.rotulo(&ram);
            // Sem cruzar o espelho: (off + limite) < $800.
            m.ld_a_mem(RAM_NES + zp as u16 + 1);
            m.and_imm(0x07);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(RAM_NES + zp as u16);
            m.add_a_imm(limite);
            m.ld_r_r(REG_A, REG_L);
            m.adc_a_imm(0);
            m.cp_imm(8);
            m.jp_cond_rotulo(COND_NC, &original);
            // Pagina 0 do espelho: nao sobrescrever zp/zp+1.
            m.ld_a_mem(RAM_NES + zp as u16 + 1);
            m.and_imm(0x07);
            m.jr_cond_rotulo(COND_Z, &pagina0);
            m.jr_rotulo(&seguro);
            m.rotulo(&pagina0);
            m.ld_a_mem(RAM_NES + zp as u16);
            m.add_a_r(REG_Y6502);
            m.jr_cond_rotulo(COND_C, &seguro);
            m.cp_imm(zp.wrapping_add(2));
            m.jr_cond_rotulo(COND_NC, &seguro);
            m.ld_a_mem(RAM_NES + zp as u16);
            m.add_a_imm(limite);
            m.jp_cond_rotulo(COND_C, &original);
            m.cp_imm(zp.wrapping_add(1));
            m.jp_cond_rotulo(COND_NC, &original);
            m.rotulo(&seguro);
            // HL = RAM_NES | (ponteiro+Y & $7FF).
            m.ld_a_mem(RAM_NES + zp as u16 + 1);
            m.and_imm(0x07);
            m.or_imm((RAM_NES >> 8) as u8);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(RAM_NES + zp as u16);
            m.add_a_r(REG_Y6502);
            m.ld_r_r(REG_L, REG_A);
            m.jr_cond_rotulo(COND_NC, &hl_pronto);
            m.inc_r(REG_H);
            m.jr_rotulo(&hl_pronto);
            m.rotulo(&sram);
            // Sem cruzar a janela: (off + limite) < $2000.
            m.ld_a_mem(RAM_NES + zp as u16 + 1);
            m.and_imm(0x1f);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(RAM_NES + zp as u16);
            m.add_a_imm(limite);
            m.ld_r_r(REG_A, REG_L);
            m.adc_a_imm(0);
            m.cp_imm(0x20);
            m.jp_cond_rotulo(COND_NC, &original);
            // HL = $A000 | (ponteiro+Y & $1FFF).
            m.ld_a_mem(RAM_NES + zp as u16 + 1);
            m.and_imm(0x1f);
            m.or_imm(0xa0);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(RAM_NES + zp as u16);
            m.add_a_r(REG_Y6502);
            m.ld_r_r(REG_L, REG_A);
            m.jr_cond_rotulo(COND_NC, &hl_pronto);
            m.inc_r(REG_H);
            m.rotulo(&hl_pronto);
            m.push_bc();
            m.push_de();
            m.ld_r_r(REG_C, REG_A6502); // valor (A do NES)
            m.ld_a_mem(TEMP3);
            m.ld_r_r(REG_B, REG_A); // voltas
            m.rotulo(&laco);
            m.ld_r_r(REG_HL, REG_C);
            m.ld_r_r(REG_A, REG_L);
            m.add_a_imm(passo);
            m.ld_r_r(REG_L, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry);
            m.inc_r(REG_H);
            m.rotulo(&sem_carry);
            m.dec_r(REG_B);
            m.jr_cond_rotulo(COND_NZ, &laco);
            m.pop_de();
            m.pop_bc();
            m.ld_r_imm(REG_Y6502, limite);
            m.res_r(7, REG_P6502); // N = 0 (CPY final)
            m.set_r(1, REG_P6502); // Z = 1
            m.set_r(0, REG_P6502); // C = 1 (Y == limite)
            saltar_para(m, ctx, bloco.identidade(), saida);
        }
        Fusao::CopiaIndireta4 {
            fonte,
            zp_destino,
            zp_soma0,
            zp_soma1,
            limite,
            saida,
        } => {
            // Guardas: Y<limite com (limite-Y)%4==0, X+(limite-Y)
            // <=256, ponteiro destino na RAM sem cruzar o espelho
            // e sem sobrescrever zp_destino/zp_soma. Fora disso, o
            // original byte a byte.
            let x_ok = m.rotulo_local("ind4_x_ok");
            let pagina0 = m.rotulo_local("ind4_pagina0");
            let seguro = m.rotulo_local("ind4_seguro");
            let sem_carry_fonte = m.rotulo_local("ind4_fonte_sem_carry");
            let sem_carry_destino = m.rotulo_local("ind4_destino_sem_carry");
            let destino_pronto = m.rotulo_local("ind4_destino_pronto");
            let laco = m.rotulo_local("ind4_laco");
            let sem_overflow = m.rotulo_local("ind4_sem_overflow");
            let overflow_pronto = m.rotulo_local("ind4_overflow_pronto");
            m.ld_r_imm(REG_A, limite);
            m.sub_r(REG_Y6502);
            m.jp_cond_rotulo(COND_C, &original);
            m.jp_cond_rotulo(COND_Z, &original);
            m.ld_mem_a(TEMP2); // diferenca = bytes a copiar
            m.and_imm(0x03);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.ld_a_mem(TEMP2);
            m.add_a_r(REG_X6502);
            m.jr_cond_rotulo(COND_NC, &x_ok);
            m.or_r(REG_A);
            m.jp_cond_rotulo(COND_NZ, &original);
            m.rotulo(&x_ok);
            // Ponteiro destino na RAM, sem cruzar o espelho.
            m.ld_a_mem(RAM_NES + zp_destino as u16 + 1);
            m.cp_imm(0x20);
            m.jp_cond_rotulo(COND_NC, &original);
            m.ld_a_mem(RAM_NES + zp_destino as u16 + 1);
            m.and_imm(0x07);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(RAM_NES + zp_destino as u16);
            m.add_a_imm(limite);
            m.ld_r_r(REG_A, REG_L);
            m.adc_a_imm(0);
            m.cp_imm(8);
            m.jp_cond_rotulo(COND_NC, &original);
            m.ld_a_mem(RAM_NES + zp_destino as u16 + 1);
            m.and_imm(0x07);
            m.jr_cond_rotulo(COND_Z, &pagina0);
            m.jr_rotulo(&seguro);
            m.rotulo(&pagina0);
            let zp_max = zp_destino.max(zp_soma0).max(zp_soma1);
            let zp_min = zp_destino.min(zp_soma0).min(zp_soma1);
            m.ld_a_mem(RAM_NES + zp_destino as u16);
            m.add_a_r(REG_Y6502);
            m.jr_cond_rotulo(COND_C, &seguro);
            m.cp_imm(zp_max.wrapping_add(2));
            m.jr_cond_rotulo(COND_NC, &seguro);
            m.ld_a_mem(RAM_NES + zp_destino as u16);
            m.add_a_imm(limite);
            m.jp_cond_rotulo(COND_C, &original);
            m.cp_imm(zp_min.wrapping_add(1));
            m.jp_cond_rotulo(COND_NC, &original);
            m.rotulo(&seguro);
            // X final na pilha (sobrevive ao laco e a ISR).
            m.ld_a_mem(TEMP2);
            m.add_a_r(REG_X6502);
            m.push_af();
            m.push_bc();
            m.push_de();
            // HL = fonte na WRAM + X; DE = destino mapeado + Y.
            m.ld_hl_imm(0xd000 | (fonte & 0x0fff));
            m.ld_r_r(REG_A, REG_X6502);
            m.add_a_r(REG_L);
            m.ld_r_r(REG_L, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_fonte);
            m.inc_r(REG_H);
            m.rotulo(&sem_carry_fonte);
            // E antes de D: D e o Y residente do NES.
            m.ld_a_mem(RAM_NES + zp_destino as u16);
            m.add_a_r(REG_Y6502);
            m.ld_r_r(REG_E, REG_A);
            m.jr_cond_rotulo(COND_NC, &sem_carry_destino);
            m.ld_a_mem(RAM_NES + zp_destino as u16 + 1);
            m.and_imm(0x07);
            m.or_imm((RAM_NES >> 8) as u8);
            m.inc_r(REG_A);
            m.ld_r_r(REG_D, REG_A);
            m.jr_rotulo(&destino_pronto);
            m.rotulo(&sem_carry_destino);
            m.ld_a_mem(RAM_NES + zp_destino as u16 + 1);
            m.and_imm(0x07);
            m.or_imm((RAM_NES >> 8) as u8);
            m.ld_r_r(REG_D, REG_A);
            m.rotulo(&destino_pronto);
            m.ld_a_mem(TEMP2);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.ld_r_r(REG_B, REG_A); // voltas
            m.ld_r_imm(REG_A, banco_rom(ctx, fonte));
            m.ldh_imm_a(0x70);
            m.rotulo(&laco);
            m.ld_a_mem(RAM_NES + zp_soma0 as u16);
            m.add_a_r(REG_HL);
            m.inc_hl();
            m.ld_de_a();
            m.inc_de();
            m.ld_a_hl_mais();
            m.ld_de_a();
            m.inc_de();
            m.ld_a_hl_mais();
            m.ld_de_a();
            m.inc_de();
            m.ld_a_mem(RAM_NES + zp_soma1 as u16);
            m.add_a_r(REG_HL);
            m.inc_hl();
            m.ld_de_a();
            m.inc_de();
            m.ld_mem_a(TEMP3); // A final
            m.dec_r(REG_B);
            m.jr_cond_rotulo(COND_NZ, &laco);
            m.dec_hl();
            m.ld_r_r(REG_A, REG_HL);
            m.ld_mem_a(TEMP2); // ultimo fonte, p/ overflow
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x70);
            m.pop_de(); // Y/P residentes
            m.inc_sp();
            m.inc_sp(); // descarta BC empilhado
            m.pop_af(); // X final
            m.ld_r_r(REG_X6502, REG_A);
            m.ld_a_mem(TEMP3);
            m.ld_r_r(REG_A6502, REG_A);
            m.ld_r_imm(REG_Y6502, limite);
            m.res_r(7, REG_P6502); // N = 0 (CPY final)
            m.set_r(1, REG_P6502); // Z = 1
            m.set_r(0, REG_P6502); // C = 1 (Y == limite)
            // V do ultimo ADC: ~(fonte^soma1) & (fonte^resultado).
            m.ld_a_mem(RAM_NES + zp_soma1 as u16);
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(TEMP2);
            m.xor_r(REG_L);
            m.cpl();
            m.ld_r_r(REG_L, REG_A);
            m.ld_a_mem(TEMP3);
            m.ld_r_r(REG_H, REG_A);
            m.ld_a_mem(TEMP2);
            m.xor_r(REG_H);
            m.and_r(REG_L);
            m.and_imm(0x80);
            m.jr_cond_rotulo(COND_Z, &sem_overflow);
            m.set_r(6, REG_P6502);
            m.jr_rotulo(&overflow_pronto);
            m.rotulo(&sem_overflow);
            m.res_r(6, REG_P6502);
            m.rotulo(&overflow_pronto);
            saltar_para(m, ctx, bloco.identidade(), saida);
        }
    }
    // Guarda falhou: emissão original da cabeça, sem tocar no
    // estado residente (a guarda só usou A/TEMP2/TEMP3).
    m.rotulo(&original);
    let mut estado = EstadoBloco::default();
    let ultimo = bloco.nos.len() - 1;
    for (indice, no) in bloco.nos.iter().enumerate() {
        let no_ctx = NoCtx {
            ctx,
            nz_mortas: analise.nz_mortas[indice_global + indice],
            todas_mortas: analise.todas_mortas[indice_global + indice],
            cair_para_seguinte: false,
            seguinte_cabeca: analise
                .cabeca_de_laco
                .contains(&seguinte_identidade(ctx.mapper, ctx.bancos_prg, ctx.prg_16k, no)),
        };
        emitir_no(m, &no_ctx, no, &mut estado);
    }
    if !bloco.nos[ultimo].operacao.eh_terminadora() {
        materializar_nz(m, ctx, &mut estado);
        saltar_para(
            m,
            ctx,
            bloco.nos[ultimo].identidade(),
            bloco.nos[ultimo].seguinte(),
        );
    }
    vec![inicio_bloco; bloco.nos.len()]
}


/// Despachante por tabela (etapa 11): ASL A; TAY; LDA ($zp),Y;
/// STA $zp+2; INY; LDA ($zp),Y; STA $zp+3; JMP ($zp+2). O caminho
/// generico pagava duas leituras indiretas com troca de banco por
/// byte e o salto indireto; aqui o par sai com uma troca so (ou
/// pelo ler_memoria generico fora da ROM/mesma pagina).
fn reconhecer_despachante_tabela(bloco: &BlocoSemantico, analise: &Analise) -> Option<u8> {
    if bloco.nos[1..]
        .iter()
        .any(|no| analise.alvos.contains(&no.identidade()))
    {
        return None;
    }
    let ops: Vec<Operacao> = bloco.nos.iter().map(|no| no.operacao).collect();
    match ops.as_slice() {
        [
            Operacao::DeslocarEsquerda(AlvoDeslocamento::Acumulador),
            Operacao::Transferir {
                de: Registrador::A,
                para: Registrador::Y,
            },
            Operacao::Carregar(Registrador::A, Fonte::IndiretoY(zp)),
            Operacao::Armazenar(Registrador::A, Destino::PaginaZero(zp_lo)),
            Operacao::IncrementarRegistrador(Registrador::Y),
            Operacao::Carregar(Registrador::A, Fonte::IndiretoY(zp2)),
            Operacao::Armazenar(Registrador::A, Destino::PaginaZero(zp_hi)),
            Operacao::SaltarIndireto(ponteiro),
        ] if zp == zp2
            && *zp_lo == zp.wrapping_add(2)
            && *zp_hi == zp.wrapping_add(3)
            && *ponteiro == (*zp as u16 + 2)
            && *zp <= 0xfc =>
        {
            Some(*zp)
        }
        _ => None,
    }
}

fn emitir_despachante_tabela(m: &mut Montador, ctx: &Contexto, zp: u8) {
    let generico = m.rotulo_local("desp_tabela_generico");
    let fim = m.rotulo_local("desp_tabela_fim");
    let carry_setado = m.rotulo_local("desp_tabela_carry");
    let carry_pronto = m.rotulo_local("desp_tabela_carry_pronto");
    m.sla_r(REG_A6502);
    m.ld_r_r(REG_Y6502, REG_A6502);
    m.jr_cond_rotulo(COND_C, &carry_setado);
    m.res_r(0, REG_P6502);
    m.jr_rotulo(&carry_pronto);
    m.rotulo(&carry_setado);
    m.set_r(0, REG_P6502);
    m.rotulo(&carry_pronto);
    m.ld_hl_imm(RAM_NES + zp as u16);
    m.ld_a_hl_mais();
    m.ld_r_r(REG_H, REG_HL);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.add_a_r(REG_Y6502);
    m.ld_r_r(REG_L, REG_A);
    let sem_carry = m.rotulo_local("desp_tabela_sem_carry");
    m.jr_cond_rotulo(COND_NC, &sem_carry);
    m.inc_r(REG_H);
    m.rotulo(&sem_carry);
    m.inc_r(REG_Y6502);
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x80);
    m.jr_cond_rotulo(COND_C, &generico);
    if ctx.mapper == 2 {
        m.cp_imm(0xc0);
        m.jr_cond_rotulo(COND_C, &generico);
    }
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0xff);
    m.jr_cond_rotulo(COND_Z, &generico);
    if ctx.rom_em_wram {
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x30);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.or_r(REG_A);
        let banco1 = m.rotulo_local("desp_tabela_banco1");
        let banco_pronto = m.rotulo_local("desp_tabela_banco_pronto");
        m.jr_cond_rotulo(COND_Z, &banco1);
        m.add_a_imm(4);
        m.jr_rotulo(&banco_pronto);
        m.rotulo(&banco1);
        m.ld_r_imm(REG_A, 1);
        m.rotulo(&banco_pronto);
        m.di();
        m.ldh_imm_a(0x70);
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x0f);
        m.or_imm(0xd0);
        m.ld_r_r(REG_H, REG_A);
        m.ld_a_hl_mais();
        m.ldh_imm_a((TEMP0 & 0xff) as u8);
        m.ld_r_r(REG_A, REG_HL);
        m.ld_r_r(REG_A6502, REG_A);
        m.ld_r_imm(REG_A, 1);
        m.ldh_imm_a(0x70);
        m.ei();
    } else {
        m.ld_r_r(REG_A, REG_H);
        m.cp_imm(0xc0);
        let alto = m.rotulo_local("desp_tabela_alto");
        let banco_pronto = m.rotulo_local("desp_tabela_banco_pronto");
        m.jr_cond_rotulo(COND_NC, &alto);
        m.ld_r_imm(REG_A, ctx.banco_prg0);
        m.jr_rotulo(&banco_pronto);
        m.rotulo(&alto);
        m.ld_r_imm(REG_A, ctx.banco_prg1);
        m.rotulo(&banco_pronto);
        m.di();
        m.ld_mem_a(0x2000);
        m.ld_r_r(REG_A, REG_H);
        m.and_imm(0x3f);
        m.or_imm(0x40);
        m.ld_r_r(REG_H, REG_A);
        m.ld_a_hl_mais();
        m.ldh_imm_a((TEMP0 & 0xff) as u8);
        m.ld_r_r(REG_A, REG_HL);
        m.ld_r_r(REG_A6502, REG_A);
        m.ld_a_mem(BANCO_CODIGO);
        m.ld_mem_a(0x2000);
        m.ei();
    }
    m.jr_rotulo(&fim);
    m.rotulo(&generico);
    m.call(ctx.rotina("ler_memoria"));
    m.ldh_imm_a((TEMP0 & 0xff) as u8);
    m.inc_hl();
    m.call(ctx.rotina("ler_memoria"));
    m.ld_r_r(REG_A6502, REG_A);
    m.rotulo(&fim);
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.ld_mem_a(RAM_NES + zp as u16 + 2);
    m.ld_r_r(REG_A, REG_A6502);
    m.ld_mem_a(RAM_NES + zp as u16 + 3);
    m.or_r(REG_A);
    let z_limpo = m.rotulo_local("desp_tabela_z_limpo");
    let n_limpo = m.rotulo_local("desp_tabela_n_limpo");
    let flags_prontas = m.rotulo_local("desp_tabela_flags");
    m.jr_cond_rotulo(COND_NZ, &z_limpo);
    m.set_r(1, REG_P6502);
    m.jr_rotulo(&n_limpo);
    m.rotulo(&z_limpo);
    m.res_r(1, REG_P6502);
    m.rotulo(&n_limpo);
    let n_setado = m.rotulo_local("desp_tabela_n_setado");
    m.bit_r(7, REG_A6502);
    m.jr_cond_rotulo(COND_NZ, &n_setado);
    m.res_r(7, REG_P6502);
    m.jr_rotulo(&flags_prontas);
    m.rotulo(&n_setado);
    m.set_r(7, REG_P6502);
    m.rotulo(&flags_prontas);
    m.ld_r_r(REG_H, REG_A6502);
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.jp(ctx.rotina("despachar"));
}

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
    if analise.cabeca_de_laco.contains(&bloco.identidade()) {
        fronteira_nmi(m, ctx, bloco.inicio);
    }
    // Espera do sprite 0 (etapa 11): polling do split vira uma
    // leitura e saída com estado real; a Window/STAT faz o split.
    if let Some(padrao) = reconhecer_espera_sprite0(bloco, analise) {
        emitir_espera_sprite0(m, ctx, &padrao);
        let ultimo_no = &bloco.nos[bloco.nos.len() - 1];
        if !cair_para_seguinte {
            saltar_para(m, ctx, ultimo_no.identidade(), ultimo_no.seguinte());
        }
        return vec![inicio_bloco; bloco.nos.len()];
    }
    // Despachante por tabela (etapa 11).
    if let Some(zp) = reconhecer_despachante_tabela(bloco, analise) {
        emitir_despachante_tabela(m, ctx, zp);
        return vec![inicio_bloco; bloco.nos.len()];
    }
    // Fusão de laço de upload em lote (etapa 10): o bloco inteiro
    // vira uma chamada em bloco, com o mesmo estado final.
    if let Some(padrao) = reconhecer_lote(bloco, analise) {
        emitir_lote(m, ctx, &padrao);
        let ultimo_no = &bloco.nos[bloco.nos.len() - 1];
        if !cair_para_seguinte {
            saltar_para(m, ctx, ultimo_no.identidade(), ultimo_no.seguinte());
        }
        return vec![inicio_bloco; bloco.nos.len()];
    }
    // Fusões de laços quentes multi-bloco (protótipo etapa 11):
    // guarda em tempo de execução + laço enxuto, com a emissão
    // original da cabeça como caminho de guarda falhada.
    if let Some(fusao) = ctx.fusoes.get(&bloco.inicio) {
        let fusao = *fusao;
        return emitir_fusao(m, ctx, bloco, analise, indice_global, &fusao, inicio_bloco);
    }
    let mut enderecos = Vec::with_capacity(bloco.nos.len());
    let ultimo = bloco.nos.len() - 1;
    for (indice, no) in bloco.nos.iter().enumerate() {
        let no_ctx = NoCtx {
            ctx,
            nz_mortas: analise.nz_mortas[indice_global + indice],
            todas_mortas: analise.todas_mortas[indice_global + indice],
            cair_para_seguinte: indice == ultimo && cair_para_seguinte,
            seguinte_cabeca: analise
                .cabeca_de_laco
                .contains(&seguinte_identidade(ctx.mapper, ctx.bancos_prg, ctx.prg_16k, no)),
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
            saltar_para(m, ctx, bloco.nos[ultimo].identidade(), bloco.nos[ultimo].seguinte());
        }
    }
    enderecos
}

// ---------------------------------------------------------------------
// Geração da ROM pelo caminho semântico
// ---------------------------------------------------------------------

// ---------------------------------------------------------------------
// Decisão de apresentação (etapa 12): detecção no PC, refluxo ou
// fallback declarado. Rede neural nunca decide aqui.
// ---------------------------------------------------------------------

struct DecisaoApresentacao {
    modo: ModoApresentacaoRuntime,
    hud_linha: u8,
    logo_linha: u8,
    logo_ativo: bool,
    hud_campos: [CampoRuntime; 12],
    hud_campos_quantidade: u8,
    logo_campos: [CampoRuntime; 12],
    logo_campos_quantidade: u8,
    tile_vazio: u8,
    texto_sprite_tiles: [u8; 4],
    texto_sprite_destinos: [(u8, u8); 4],
    texto_sprite_quantidade: u8,
    texto_sprite_atributo: u8,
    relatorio: String,
}

impl DecisaoApresentacao {
    fn simples(modo: ModoApresentacaoRuntime, relatorio: String) -> Self {
        Self {
            modo,
            hud_linha: 3,
            logo_linha: 9,
            logo_ativo: true,
            hud_campos: [CAMPO_RUNTIME_VAZIO; 12],
            hud_campos_quantidade: 0,
            logo_campos: [CAMPO_RUNTIME_VAZIO; 12],
            logo_campos_quantidade: 0,
            tile_vazio: 0,
            texto_sprite_tiles: [0; 4],
            texto_sprite_destinos: [(0, 0); 4],
            texto_sprite_quantidade: 0,
            texto_sprite_atributo: 0,
            relatorio,
        }
    }
}

fn decidir_apresentacao(
    rom: &ines::Rom,
    resolvido: &perfil::Resolvido,
) -> Result<DecisaoApresentacao, Erro> {
    use perfil::{FonteHud, ModoHud, ModoLogo, PosicaoHud, TextoTelaCheia};
    use semantica::apresentacao::{analisar, coletar_amostras, diferencial_apresentacao, Nivel};

    let perfil = &resolvido.perfil;
    if perfil.hud == ModoHud::Desligado {
        return Ok(DecisaoApresentacao::simples(
            ModoApresentacaoRuntime::Desligada,
            "apresentacao (etapa 12): faixa desligada pelo perfil; Window nunca liga, cena no corte centrado".to_string(),
        ));
    }
    if perfil.hud_fonte == FonteHud::Propria {
        return Err(Erro::MapperNaoSuportado(
            "perfil pede apresentacao.hud_fonte = propria, mas fonte propria exigida ainda nao tem materializacao provada; use original ou propria-se-provada. Nenhum arquivo foi gerado.".to_string(),
        ));
    }
    if perfil.texto_tela_cheia == TextoTelaCheia::Refluxo {
        return Err(Erro::MapperNaoSuportado(
            "perfil pede apresentacao.texto_tela_cheia = refluxo, ainda sem materializacao (dialogo de tela cheia nao reflui na v1); use nao. Nenhum arquivo foi gerado.".to_string(),
        ));
    }
    if perfil.hud == ModoHud::Compacto {
        return Err(Erro::MapperNaoSuportado(
            "perfil pede apresentacao.hud = compacto, mas a fonte compacta de 6 px exige caractere provado e ainda nao tem materializacao nesta etapa; use refluxo ou automatico. Nenhum arquivo foi gerado.".to_string(),
        ));
    }
    if perfil.hud_posicao == PosicaoHud::Base && perfil.hud.exigido() {
        return Err(Erro::MapperNaoSuportado(
            "perfil pede apresentacao.hud_posicao = base com refluxo exigido, ainda sem materializacao (Window unica no topo); use original/topo. Nenhum arquivo foi gerado.".to_string(),
        ));
    }

    let quadros = perfil
        .quadros_apresentacao
        .unwrap_or(perfil.quadros_trace);
    let amostras = coletar_amostras(rom, resolvido, quadros)
        .map_err(|erro| Erro::MapperNaoSuportado(format!("apresentacao: {erro}")))?;
    let analise = analisar(&amostras, perfil);
    let mut relatorio = analise.relatorio();
    if perfil.hud_fonte == FonteHud::PropriaSeProvada {
        relatorio.push_str("  fonte propria-se-provada: nenhum caractere provado o bastante para trocar o glifo; transplante do tile original mantido\n");
    }
    if perfil.hud_posicao == PosicaoHud::Base {
        relatorio.push_str("  hud_posicao = base sem materializacao: automatico cai para a faixa comprimida declarando\n");
        return Ok(DecisaoApresentacao::simples(
            ModoApresentacaoRuntime::Comprimida,
            relatorio,
        ));
    }
    let minimo = match perfil.hud_confianca_minima {
        perfil::ConfiancaMinima::Provado => Nivel::Provado,
        perfil::ConfiancaMinima::Provavel => Nivel::Provavel,
    };

    // Campos manuais declarados vencem a deteccao (prova do usuario).
    let manual = if perfil.hud_campos.is_empty() {
        None
    } else {
        let linha_inicio = perfil.hud_campos.iter().map(|c| c.linha).min().unwrap();
        let mut campos = [CAMPO_RUNTIME_VAZIO; 12];
        let mut ocupadas = [[false; 20]; 6];
        let mut erro_manual: Option<String> = None;
        if perfil.hud_campos.len() > 12 {
            erro_manual = Some("mais de 12 campos manuais".to_string());
        }
        for (indice, campo) in perfil.hud_campos.iter().enumerate() {
            let largura = campo.coluna_fim - campo.coluna_inicio + 1;
            if campo.linha > linha_inicio + 1 {
                erro_manual = Some(format!(
                    "campo manual fora das 2 linhas do HUD suportadas: {}",
                    campo.texto()
                ));
            }
            if campo.destino_coluna + largura > 20
                || campo.destino_linha >= perfil.hud_linhas_max
            {
                erro_manual = Some(format!("campo manual nao cabe no destino: {}", campo.texto()));
            }
            for coluna in campo.destino_coluna..campo.destino_coluna + largura {
                if ocupadas[campo.destino_linha as usize][coluna as usize] {
                    erro_manual = Some(format!("campos manuais se sobrepoem: {}", campo.texto()));
                }
                ocupadas[campo.destino_linha as usize][coluna as usize] = true;
            }
            if indice < 12 {
                campos[indice] = CampoRuntime {
                    linha_relativa: campo.linha - linha_inicio,
                    coluna: campo.coluna_inicio,
                    largura,
                    destino_coluna: campo.destino_coluna,
                    destino_linha: campo.destino_linha,
                    altura: 1,
                };
            }
        }
        match erro_manual {
            Some(erro) => {
                if perfil.hud.exigido() {
                    return Err(Erro::MapperNaoSuportado(format!(
                        "apresentacao.hud_campo invalido para o runtime: {erro}. Nenhum arquivo foi gerado."
                    )));
                }
                relatorio.push_str(&format!(
                    "  campos manuais recusados ({erro}); automatico cai para a faixa comprimida\n"
                ));
                return Ok(DecisaoApresentacao::simples(
                    ModoApresentacaoRuntime::Comprimida,
                    relatorio,
                ));
            }
            None => Some((linha_inicio, campos, perfil.hud_campos.len() as u8)),
        }
    };

    let hud = analise.melhor_hud(minimo);
    let logo = analise.melhor_logo(minimo);
    if perfil.logo == ModoLogo::Recompor && logo.is_none() && perfil.hud != ModoHud::FaixaComprimida {
        return Err(Erro::MapperNaoSuportado(format!(
            "perfil pede apresentacao.logo = recompor, mas nenhum logo {} foi detectado com cobertura em {quadros} amostras; ajuste descoberta.quadros_apresentacao ou use logo = automatico/comprimido.\n{relatorio}Nenhum arquivo foi gerado.",
            minimo.nome()
        )));
    }
    if perfil.hud == ModoHud::FaixaComprimida {
        relatorio.push_str("  decisao: faixa-comprimida pelo perfil (reproduz a apresentacao da etapa 11)\n");
        return Ok(DecisaoApresentacao::simples(
            ModoApresentacaoRuntime::Comprimida,
            relatorio,
        ));
    }
    if manual.is_none() && hud.is_none() {
        let motivo = analise
            .candidatos
            .iter()
            .filter(|c| c.tipo == semantica::apresentacao::TipoCandidato::Hud)
            .filter_map(|c| c.motivo_recusa.clone())
            .next()
            .unwrap_or_else(|| "nenhum candidato de HUD nas amostras".to_string());
        if perfil.hud.exigido() {
            return Err(Erro::MapperNaoSuportado(format!(
                "perfil pede apresentacao.hud = refluxo, mas nenhum HUD {} suportado foi provado em {quadros} amostras ({motivo}); aumente descoberta.quadros_apresentacao, declare apresentacao.hud_campo ou use automatico.\n{relatorio}Nenhum arquivo foi gerado.",
                minimo.nome()
            )));
        }
        relatorio.push_str(&format!(
            "  decisao: automatico sem prova ({motivo}); cai para a faixa comprimida atual, declarando\n"
        ));
        return Ok(DecisaoApresentacao::simples(
            ModoApresentacaoRuntime::Comprimida,
            relatorio,
        ));
    }

    // Refluxo provado (ou manual declarado).
    let mut decisao = DecisaoApresentacao::simples(ModoApresentacaoRuntime::Refluxo, String::new());
    if let Some((linha_inicio, campos, quantidade)) = manual {
        decisao.hud_linha = linha_inicio;
        decisao.hud_campos = campos;
        decisao.hud_campos_quantidade = quantidade;
        relatorio.push_str("  decisao: refluxo por campos manuais declarados no perfil\n");
    } else {
        let hud = hud.unwrap();
        decisao.hud_linha = hud.linha_inicio;
        decisao.tile_vazio = hud.tile_vazio;
        decisao.hud_campos_quantidade = hud.campos.len().min(12) as u8;
        for (indice, campo) in hud.campos.iter().take(12).enumerate() {
            let (destino_coluna, destino_linha) = campo.destino.unwrap_or((0, 0));
            decisao.hud_campos[indice] = CampoRuntime {
                linha_relativa: campo.linha - hud.linha_inicio,
                coluna: campo.coluna_inicio,
                largura: campo.largura_maxima,
                destino_coluna,
                destino_linha,
                altura: 1,
            };
            if let Some(texto) = &campo.texto_sprite {
                decisao.texto_sprite_quantidade = texto.tiles.len().min(4) as u8;
                decisao.texto_sprite_atributo = (texto.atributo_sprite & 0x03)
                    | if texto.padrao_sprite { 0x08 } else { 0 };
                for (i, &tile) in texto.tiles.iter().take(4).enumerate() {
                    decisao.texto_sprite_tiles[i] = tile;
                    decisao.texto_sprite_destinos[i] = (
                        (destino_coluna + campo.largura_maxima + i as u8) * 8,
                        destino_linha * 8,
                    );
                }
            }
        }
        let diferencial = diferencial_apresentacao(&amostras, hud);
        relatorio.push_str(&format!(
            "  decisao: refluxo do HUD {} (linhas {}-{}, {} linhas destino, contador sem adiamento sob backlog)\n  diferencial de apresentacao do HUD: {} amostras, {} campos, {} divergencias, cobertura minima {:.0}%\n",
            hud.nivel.nome(),
            hud.linha_inicio,
            hud.linha_inicio + hud.altura - 1,
            hud.linhas_destino,
            diferencial.amostras_comparadas,
            diferencial.campos_comparados,
            diferencial.divergencias,
            diferencial.cobertura_minima * 100.0
        ));
    }
    match (perfil.logo, logo) {
        (ModoLogo::Comprimido | ModoLogo::Original, _) => {
            decisao.logo_ativo = false;
            relatorio.push_str("  logo: faixa de logo desligada pelo perfil (corte puro no titulo)\n");
        }
        (_, Some(logo)) => {
            decisao.logo_linha = logo.linha_inicio - 1;
            decisao.logo_ativo = true;
            decisao.logo_campos_quantidade = logo.campos.len().min(12) as u8;
            for (indice, campo) in logo.campos.iter().take(12).enumerate() {
                let (destino_coluna, destino_linha) = campo.destino.unwrap_or((0, 0));
                decisao.logo_campos[indice] = CampoRuntime {
                    linha_relativa: 1,
                    coluna: campo.coluna_inicio,
                    largura: campo.largura_maxima,
                    destino_coluna,
                    destino_linha,
                    altura: 2,
                };
            }
            let diferencial = diferencial_apresentacao(&amostras, logo);
            relatorio.push_str(&format!(
                "  logo: recomposto {} em {} linhas destino (componentes integros, sem esmagar)\n  diferencial de apresentacao do logo: {} amostras, {} campos, {} divergencias, cobertura minima {:.0}%\n",
                logo.nivel.nome(),
                logo.linhas_destino,
                diferencial.amostras_comparadas,
                diferencial.campos_comparados,
                diferencial.divergencias,
                diferencial.cobertura_minima * 100.0
            ));
        }
        (_, None) => {
            decisao.logo_ativo = false;
            relatorio.push_str("  logo: nenhum candidato provado; faixa de logo desligada, titulo no corte (declarado)\n");
        }
    }
    decisao.relatorio = relatorio;
    Ok(decisao)
}

/// Gera a ROM .gbc rebaixando a IR semântica (etapa 3). Com `trace`
/// (oráculo, nº de quadros), o relatório inclui o custo estimado por
/// quadro da máquina do GBC contra o orçamento.
pub fn gerar_semantico(
    rom: &ines::Rom,
    programa: &ProgramaElevado,
    trace: Option<(&Trace, u64)>,
) -> Result<ResultadoGeracao, Erro> {
    gerar_semantico_com_perfil(rom, programa, trace, &perfil::resolver_automatico(rom))
}

/// Geracao semantica com perfil resolvido (etapa 9): todas as
/// decisoes ja vem resolvidas do PC e viram constantes na ROM —
/// perfil nao custa ciclo nenhum no GBC.
pub fn gerar_semantico_com_perfil(
    rom: &ines::Rom,
    programa: &ProgramaElevado,
    trace: Option<(&Trace, u64)>,
    resolvido: &perfil::Resolvido,
) -> Result<ResultadoGeracao, Erro> {
    crate::validar_perfil(resolvido)?;
    if programa.blocos.is_empty() {
        return Err(Erro::SemInstrucoes);
    }
    // Etapa 8: ROM gerada para NROM/UxROM/CNROM. MMC1 fica no
    // oraculo/IR (serial, modos PRG/CHR e espelhamento dinamico
    // provados no diferencial; rebaixamento e etapa futura) —
    // recusar claro em vez de gerar ROM errada.
    if rom.cabecalho.mapper == 1 {
        return Err(Erro::MapperNaoSuportado(
            "mapper 1/MMC1: oraculo e IR suportados na etapa 8, mas a ROM .gbc \
             ainda nao e gerada (rebaixamento do MMC1 e etapa futura). \
             Nenhum arquivo foi gerado."
                .to_string(),
        ));
    }
    if !matches!(rom.cabecalho.mapper, 0 | 2 | 3) {
        return Err(Erro::MapperNaoSuportado(format!(
            "mapper {} ({}) nao suportado na geracao semantica",
            rom.cabecalho.mapper,
            ines::nome_mapper(rom.cabecalho.mapper)
        )));
    }
    ines::validar_mapper(rom).map_err(Erro::MapperNaoSuportado)?;
    let decisao_apresentacao = decidir_apresentacao(rom, resolvido)?;
    let mapper = rom.cabecalho.mapper;
    let bancos_prg = ines::bancos_prg_16k(rom);
    let prg_16k = rom.prg.len() == 16 * 1024 && matches!(mapper, 0 | 3);
    let mut blocos: Vec<BlocoSemantico> = programa.blocos.clone();
    blocos.sort_by_key(|bloco| bloco.identidade());
    let analise = analisar(&blocos, vetor(rom, 0), mapper, bancos_prg, prg_16k);
    let audio_detectado = detectar_audio_desacoplado(&blocos, mapper);
    let folhas = detectar_folhas(&blocos, mapper, bancos_prg, prg_16k);
    let (simples, retornos_simples) = detectar_simples(&blocos);
    let fusoes = detectar_fusoes(&blocos, &analise, prg_16k);
    let audio = match resolvido.perfil.tick_audio {
        perfil::TickAudio::Desligado => None,
        perfil::TickAudio::Automatico => audio_detectado,
        perfil::TickAudio::Ligado => match audio_detectado {
            Some(audio) => Some(audio),
            None => {
                return Err(Erro::MapperNaoSuportado(
                    "perfil pede som.tick_desacoplado = ligado, mas a analise da IR nao \
                     provou o padrao do driver (chamador unico, entrega em cabeca de laco, \
                     latch do triangulo); use automatico ou desligado. Nenhum arquivo foi gerado."
                        .to_string(),
                ))
            }
        },
    };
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

    let (paleta_rgb555, relatorio_rede_cor) = crate::runtime::tabela_paleta(
        resolvido.perfil.paleta,
        resolvido.perfil.rede_neural,
    );
    let config_provisoria = ConfigRuntime {
        vetor_reset: vetor(rom, 1),
        vetor_nmi: vetor(rom, 0),
        vetor_irq: vetor(rom, 2),
        espelhamento: espelhamento_do_perfil(rom, resolvido),
        tem_chr: !rom.chr.is_empty(),
        chr_tiles_vazios: crate::runtime::tiles_vazios_chr(&rom.chr),
        banco_prg0: 2,
        banco_prg1: 3,
        banco_chr: 4,
        banco_tabela: 5,
        prg_16k,
        mapper,
        bancos_prg: bancos_prg as u8,
        bancos_chr_8k: ines::bancos_chr_8k(rom).max(1) as u8,
        // Dummy nao-zero no CNROM: o runtime final tem o caminho
        // GDMA e a medicao provisoria precisa do mesmo tamanho.
        banco_chr_convertida: if mapper == 3 { 1 } else { 0 },
        tick_audio: audio.map_or(0, |audio| audio.tick),
        contador_triangulo: audio.map_or(0, |audio| audio.contador_triangulo),
        teto_fila_nmi: resolvido.perfil.teto_fila_nmi,
        teto_ticks_audio: resolvido.perfil.teto_ticks_audio,
        apresentacao: decisao_apresentacao.modo,
        hud_linha: decisao_apresentacao.hud_linha,
        logo_linha: decisao_apresentacao.logo_linha,
        logo_ativo: decisao_apresentacao.logo_ativo,
        hud_campos: decisao_apresentacao.hud_campos,
        hud_campos_quantidade: decisao_apresentacao.hud_campos_quantidade,
        logo_campos: decisao_apresentacao.logo_campos,
        logo_campos_quantidade: decisao_apresentacao.logo_campos_quantidade,
        tile_vazio: decisao_apresentacao.tile_vazio,
        texto_sprite_tiles: decisao_apresentacao.texto_sprite_tiles,
        texto_sprite_destinos: decisao_apresentacao.texto_sprite_destinos,
        texto_sprite_quantidade: decisao_apresentacao.texto_sprite_quantidade,
        texto_sprite_atributo: decisao_apresentacao.texto_sprite_atributo,
        paleta_rgb555,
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
    let mapa_maximo: BTreeMap<Identidade, (u8, u16)> = blocos
        .iter()
        .flat_map(|b| b.nos.iter())
        .map(|no| (no.identidade(), (250u8, 0x4000u16)))
        .collect();
    let ctx_maximo = Contexto {
        mapa: mapa_maximo,
        mapper,
        bancos_prg,
        banco_atual: 1,
        runtime: rotulos_provisorios.clone(),
        shims: shims_provisorios.clone(),
        vetor_irq: vetor(rom, 2),
        banco_prg0: 2,
        banco_prg1: 3,
        rom_em_wram: prg_16k,
        prg_16k,
        audio,
        teto_fila_nmi: resolvido.perfil.teto_fila_nmi,
        folhas: folhas.clone(),
        simples: simples.clone(),
        retornos_simples: retornos_simples.clone(),
        fusoes: fusoes.clone(),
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

    // Layout MBC5: codigo, PRG (UxROM: todos os bancos; NROM/CNROM:
    // janela baixa + alta), CHR (todos os bancos), tabela do
    // despachante (UxROM: uma secao de 16K entradas por banco PRG
    // mais a secao fixa; demais: 32K entradas por endereco).
    let banco_prg0 = (1 + bancos_codigo) as u8;
    let (banco_prg1, banco_chr) = if mapper == 2 {
        (
            banco_prg0 + bancos_prg as u8 - 1,
            banco_prg0 + bancos_prg as u8,
        )
    } else {
        (banco_prg0 + 1, banco_prg0 + 2)
    };
    let bancos_chr = rom.chr.len().div_ceil(16 * 1024).max(1);
    // CNROM: copia pre-convertida da CHR (mesmo tamanho) depois da
    // CHR original, para a troca de banco ser GDMA (etapa 8).
    let banco_chr_convertida = if mapper == 3 {
        banco_chr + bancos_chr as u8
    } else {
        0
    };
    let banco_tabela = banco_chr
        + bancos_chr as u8
        + if mapper == 3 { bancos_chr as u8 } else { 0 };
    let bancos_tabela = if mapper == 2 { (bancos_prg + 1) * 4 } else { 8 };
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
        banco_chr_convertida,
        ..config_provisoria
    };
    let (runtime_bytes, rotulos) = montar_runtime(config).map_err(Erro::Montagem)?;
    assert_eq!(runtime_bytes.len(), runtime_provisorio.len(), "runtime final difere da medicao provisoria");
    let (shims_bytes, shims) = gerar_shims(&shims_coletados, &rotulos, base_shims)?;

    // Cair direto: o bloco seguinte na ordem é o sucessor de queda e
    // mora no mesmo banco (adjacência por construção do layout).
    let cair_para_seguinte = |indice: usize| -> bool {
        let bloco = &blocos[indice];
        let ultimo = &bloco.nos[bloco.nos.len() - 1];
        indice + 1 < blocos.len()
            && banco_do_bloco[indice + 1] == banco_do_bloco[indice]
            && blocos[indice + 1].identidade()
                == seguinte_identidade(mapper, bancos_prg, prg_16k, ultimo)
    };

    // Medida exata com bancos reais (endereços dummy) e atribuição.
    let mut mapa_bancos: BTreeMap<Identidade, (u8, u16)> = BTreeMap::new();
    for (indice, bloco) in blocos.iter().enumerate() {
        for no in &bloco.nos {
            mapa_bancos.insert(no.identidade(), (banco_do_bloco[indice], 0x4000u16));
        }
    }
    let ctx_medida = Contexto {
        mapa: mapa_bancos,
        mapper,
        bancos_prg,
        banco_atual: 1,
        runtime: rotulos.clone(),
        shims: shims.clone(),
        vetor_irq: vetor(rom, 2),
        banco_prg0,
        banco_prg1,
        rom_em_wram: prg_16k,
        prg_16k,
        audio,
        teto_fila_nmi: resolvido.perfil.teto_fila_nmi,
        folhas: folhas.clone(),
        simples: simples.clone(),
        retornos_simples: retornos_simples.clone(),
        fusoes: fusoes.clone(),
    };
    let mut tamanhos = Vec::with_capacity(blocos.len());
    let mut deslocamentos: Vec<Vec<u16>> = Vec::with_capacity(blocos.len());
    for (indice, bloco) in blocos.iter().enumerate() {
        let ctx = Contexto {
            banco_atual: banco_do_bloco[indice],
            ..Contexto {
                mapa: ctx_medida.mapa.clone(),
                mapper,
                bancos_prg,
                banco_atual: 1,
                runtime: rotulos.clone(),
                shims: shims.clone(),
                vetor_irq: vetor(rom, 2),
                banco_prg0,
                banco_prg1,
                rom_em_wram: ctx_medida.rom_em_wram,
                prg_16k: ctx_medida.prg_16k,
                audio,
                teto_fila_nmi: resolvido.perfil.teto_fila_nmi,
                folhas: folhas.clone(),
                simples: simples.clone(),
                retornos_simples: retornos_simples.clone(),
        fusoes: fusoes.clone(),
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
    let mut mapa: BTreeMap<Identidade, (u8, u16)> = BTreeMap::new();
    for (indice, bloco) in blocos.iter().enumerate() {
        for (no, deslocamento) in bloco.nos.iter().zip(&deslocamentos[indice]) {
            mapa.insert(
                no.identidade(),
                (banco_do_bloco[indice], inicio_do_bloco[indice] + deslocamento),
            );
        }
    }
    let tamanho_codigo: usize = tamanhos.iter().sum();
    let mut codigo_por_banco: Vec<Vec<u8>> = vec![Vec::new(); bancos_codigo + 1];
    for (indice, bloco) in blocos.iter().enumerate() {
        let ctx = Contexto {
            mapa: mapa.clone(),
            mapper,
            bancos_prg,
            banco_atual: banco_do_bloco[indice],
            runtime: rotulos.clone(),
            shims: shims.clone(),
            vetor_irq: vetor(rom, 2),
            banco_prg0,
            banco_prg1,
            rom_em_wram: prg_16k,
            prg_16k,
            audio,
            teto_fila_nmi: resolvido.perfil.teto_fila_nmi,
            folhas: folhas.clone(),
            simples: simples.clone(),
            retornos_simples: retornos_simples.clone(),
        fusoes: fusoes.clone(),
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
    if mapper == 2 {
        // Todos os bancos PRG, um por banco MBC5 a partir de banco_prg0.
        for banco in 0..bancos_prg {
            let pos = (banco_prg0 as usize + banco) * 16 * 1024;
            rom_gbc[pos..pos + 16 * 1024]
                .copy_from_slice(&rom.prg[banco * 16 * 1024..(banco + 1) * 16 * 1024]);
        }
    } else {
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
    }
    if !rom.chr.is_empty() {
        let pos_chr = banco_chr as usize * 16 * 1024;
        rom_gbc[pos_chr..pos_chr + rom.chr.len()].copy_from_slice(&rom.chr);
    }
    if mapper == 3 {
        // CHR pre-convertida: por banco de 8 KiB, metade 0 (4 KiB
        // GBC) seguida da metade 1, planos intercalados por linha.
        let pos_conv = banco_chr_convertida as usize * 16 * 1024;
        for banco8k in 0..rom.chr.len() / (8 * 1024) {
            for metade in 0..2usize {
                let origem = banco8k * 8 * 1024 + metade * 4 * 1024;
                let destino = pos_conv + banco8k * 8 * 1024 + metade * 4 * 1024;
                for tile in 0..256usize {
                    for linha in 0..8usize {
                        rom_gbc[destino + tile * 16 + linha * 2] =
                            rom.chr[origem + tile * 16 + linha];
                        rom_gbc[destino + tile * 16 + linha * 2 + 1] =
                            rom.chr[origem + tile * 16 + 8 + linha];
                    }
                }
            }
        }
    }
    for ((banco_nes, endereco), (banco, endereco_gbc)) in &mapa {
        let indices: Vec<usize> = if mapper == 2 {
            // Secao por banco PRG + secao fixa (ver despachar).
            let secao = if *endereco >= 0xc000 {
                bancos_prg
            } else {
                *banco_nes as usize
            };
            vec![secao * 16 * 1024 + (*endereco as usize & 0x3fff)]
        } else {
            let base = (endereco & 0x7fff) as usize;
            if prg_16k {
                vec![base & 0x3fff, (base & 0x3fff) | 0x4000]
            } else {
                vec![base]
            }
        };
        for i in indices {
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
        "ROM .gbc gerado pela maquina semantica: mapper {} ({}), {} KiB, MBC5, {} nos de IR em {} blocos \
         rebaixados para {} banco(s) de codigo, codigo SM83 de {} bytes; {} shims gerados especificos \
         por efeito ({} bytes no banco 0): {}; acessos dinamicos (rede de seguranca generica): {} nos; \
         cabecas de laco com fronteira de NMI: {}",
        mapper,
        ines::nome_mapper(mapper),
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
    if !fusoes.is_empty() {
        let lista: Vec<String> = fusoes
            .iter()
            .map(|(inicio, fusao)| {
                format!(
                    "${inicio:04X} {}",
                    match fusao {
                        Fusao::Copia { .. } => "copia-rom-ram",
                        Fusao::Metasprite { .. } => "metasprite",
                        Fusao::PreencherStride { .. } => "preencher-stride",
                        Fusao::CopiaIndireta4 { .. } => "copia-indireta4",
                    }
                )
            })
            .collect();
        relatorio.push_str(&format!(
            "\nfusoes de lacos quentes multi-bloco (guarda + original): {}",
            lista.join(", ")
        ));
    }
    if audio.is_some() {
        relatorio.push_str(
            "\ntick de audio desacoplado da logica (prova na IR: chamador unico,              entrega na fronteira de cabeca de laco, latch do triangulo)",
        );
    }
    if resolvido.perfil.rede_neural {
        relatorio.push_str(&format!(
            "\n{}",
            relatorio_rede_neural(&blocos, &analise, trace)
        ));
    }
    if let Some(linha) = &relatorio_rede_cor {
        relatorio.push_str(&format!("\n{linha}"));
    }
    relatorio.push_str(&format!("\n{}", resolvido.relatorio()));
    relatorio.push_str(&format!("\n{}", decisao_apresentacao.relatorio));
    relatorio.push_str(&format!("\n{}", programa.relatorio.resumo()));
    if let Some((trace, quadros)) = trace {
        let custo = maquina_gbc::custo_por_quadro(programa, trace, quadros);
        relatorio.push_str(&format!("\n{}", custo.resumo()));
    }

    let mut mapa_codigo: Vec<(u8, u16, u16)> = mapa
        .iter()
        .map(|((_, endereco_nes), (banco, endereco_gbc))| (*banco, *endereco_gbc, *endereco_nes))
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
