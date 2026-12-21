// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Descoberta estatica de codigo.
//!
//! Etapa 8: mappers 0 (NROM), 2 (UxROM), 3 (CNROM) e 1 (MMC1, so
//! descoberta/oraculo/IR). A identidade do codigo e o [`Local`]
//! (banco fisico de 16 KiB + endereco da CPU): o mesmo $8000 em bancos
//! diferentes e codigo diferente. Alvo estatico na janela comutavel
//! vindo de outro banco e ambiguo por natureza (o banco mapeado so se
//! sabe executando): a descoberta o segue em todos os bancos
//! comutaveis (sobre-aproximacao declarada) e o trace do oraculo e a
//! evidencia autoritativa do que de fato executou.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ines::Rom;
use mos6502::{Instrucao, Mnemonico, ModoEndereco};

/// Endereco qualificado por banco: o mesmo endereco da CPU pode ser bancos
/// fisicos diferentes, entao o endereco sozinho nao identifica o codigo.
/// `banco` e o indice da pagina de 16 KiB da PRG.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Local {
    pub banco: u16,
    pub endereco: u16,
}

impl fmt::Display for Local {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:${:04X}", self.banco, self.endereco)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidencia {
    Vetor,
    Estatica,
    Heuristica,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TipoAresta {
    Sequencia,
    DesvioTomado,
    DesvioNaoTomado,
    Salto,
    Chamada,
}

impl fmt::Display for TipoAresta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sequencia => write!(f, "sequencia"),
            Self::DesvioTomado => write!(f, "desvio tomado"),
            Self::DesvioNaoTomado => write!(f, "desvio nao tomado"),
            Self::Salto => write!(f, "salto"),
            Self::Chamada => write!(f, "chamada"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bloco {
    pub inicio: Local,
    pub instrucoes: Vec<Local>,
    pub sucessores: Vec<(TipoAresta, Local)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidatoTabelaSalto {
    pub local: Local,
    pub tabela: u16,
    pub idioma: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct Descoberta {
    pub instrucoes: BTreeMap<Local, Instrucao>,
    pub blocos: Vec<Bloco>,
    pub funcoes: BTreeSet<Local>,
    pub entradas: Vec<( &'static str, Local)>,
    pub saltos_indiretos_nao_resolvidos: BTreeSet<Local>,
    pub alvos_fora_da_rom: BTreeSet<(Local, u16)>,
    pub conflitos_sobreposicao: BTreeSet<Local>,
    pub candidatos_tabela_salto: Vec<CandidatoTabelaSalto>,
    pub avisos: BTreeSet<String>,
    pub bytes_codigo: BTreeSet<usize>,
    pub total_prg: usize,
}

impl Descoberta {
    pub fn cobertura_percentual(&self) -> f64 {
        if self.total_prg == 0 {
            0.0
        } else {
            self.bytes_codigo.len() as f64 * 100.0 / self.total_prg as f64
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Erro {
    MapperNaoSuportado { mapper: u16, nome: &'static str },
    TamanhoPrgNaoSuportado { tamanho: usize },
    EnderecoForaDaRom(u16),
    Decodificacao(mos6502::Erro),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MapperNaoSuportado { mapper, nome } => write!(
                f,
                "mapper {mapper} ({nome}) ainda nao suportado na descoberta; \
                 a etapa 8 cobre 0/NROM, 2/UxROM, 3/CNROM e 1/MMC1"
            ),
            Self::TamanhoPrgNaoSuportado { tamanho } => write!(
                f,
                "tamanho nao suportado para o mapper: {tamanho} bytes de PRG"
            ),
            Self::EnderecoForaDaRom(endereco) => {
                write!(f, "endereco ${endereco:04X} esta fora da PRG ROM")
            }
            Self::Decodificacao(erro) => write!(f, "{erro}"),
        }
    }
}

impl std::error::Error for Erro {}

fn validar(rom: &Rom) -> Result<(), Erro> {
    if !matches!(rom.cabecalho.mapper, 0 | 1 | 2 | 3) {
        return Err(Erro::MapperNaoSuportado {
            mapper: rom.cabecalho.mapper,
            nome: ines::nome_mapper(rom.cabecalho.mapper),
        });
    }
    ines::validar_mapper(rom).map_err(|_| Erro::TamanhoPrgNaoSuportado {
        tamanho: rom.prg.len(),
    })
}

/// Ultimo banco fisico de PRG (o fixo em $C000 no UxROM e no MMC1 em
/// modo fixo-alto, o estado de reset do MMC1).
pub fn ultimo_banco(rom: &Rom) -> u16 {
    (ines::bancos_prg_16k(rom).max(1) - 1) as u16
}

/// Converte um endereco da CPU no local fisico canonico quando ele e
/// inequivoco: NROM/CNROM de 16 KiB espelham $8000-$BFFF em
/// $C000-$FFFF (canonizamos para a janela alta); janela fixa $C000 do
/// UxROM/MMC1 e o ultimo banco. Janela comutavel devolve o banco 0
/// como representante — quem precisa de todos usa
/// [`locais_de_endereco`]; quem executa usa o banco do trace.
pub fn local_de_endereco(rom: &Rom, endereco: u16) -> Option<Local> {
    locais_de_endereco(rom, endereco).into_iter().next()
}

/// Todos os locais fisicos que um endereco da CPU pode ser, dado o
/// mapper. Janela comutavel do UxROM: todos os bancos menos o fixo.
/// MMC1: os modos movem as duas janelas, entao qualquer banco pode
/// estar em qualquer janela (sobre-aproximacao estatica declarada;
/// o trace diz o que executou de verdade).
pub fn locais_de_endereco(rom: &Rom, endereco: u16) -> Vec<Local> {
    if endereco < 0x8000 {
        return Vec::new();
    }
    let bancos = ines::bancos_prg_16k(rom).max(1);
    match rom.cabecalho.mapper {
        2 => {
            if endereco >= 0xc000 {
                vec![Local { banco: ultimo_banco(rom), endereco }]
            } else {
                (0..bancos - 1)
                    .map(|banco| Local { banco: banco as u16, endereco })
                    .collect()
            }
        }
        1 => (0..bancos)
            .map(|banco| Local { banco: banco as u16, endereco })
            .collect(),
        _ => {
            if rom.prg.len() == 16 * 1024 {
                vec![Local { banco: 0, endereco: endereco | 0x4000 }]
            } else {
                vec![Local {
                    banco: if endereco >= 0xc000 { 1 } else { 0 },
                    endereco,
                }]
            }
        }
    }
}

/// Locais de um alvo de controle vindo de `origem`: alvo na mesma
/// janela comutavel da origem fica no banco da origem (desvio/chamada
/// dentro do banco); alvo comutavel vindo do banco fixo e ambiguo e
/// vai para todos os bancos comutaveis. Troca de banco seguida de
/// salto para a janela comutavel a partir de dentro dela nao e
/// resolvivel estaticamente — o trace cobre o executado.
pub fn locais_de_alvo(rom: &Rom, origem: Local, alvo: u16) -> Vec<Local> {
    if alvo < 0x8000 {
        return Vec::new();
    }
    if rom.cabecalho.mapper == 2 && alvo < 0xc000 && origem.endereco < 0xc000 {
        return vec![Local { banco: origem.banco, endereco: alvo }];
    }
    if rom.cabecalho.mapper == 1 && origem.endereco >= 0x8000 {
        // Dentro do MMC1, desvio curto fica na janela/banco correntes;
        // salto longo pode trocar de modo antes. Sobre-aproxima so
        // quando o alvo cruza de janela.
        let mesma_janela = (origem.endereco >= 0xc000) == (alvo >= 0xc000);
        if mesma_janela {
            return vec![Local { banco: origem.banco, endereco: alvo }];
        }
    }
    locais_de_endereco(rom, alvo)
}

/// Local fisico do byte `deslocamento` bytes depois de `local`,
/// atravessando a fronteira de janela ($BFFF -> $C000 cai no banco
/// fixo do UxROM; no MMC1 mantem o banco como aproximacao estatica).
pub fn local_deslocado(rom: &Rom, local: Local, deslocamento: u16) -> Option<Local> {
    let endereco = local.endereco.checked_add(deslocamento)?;
    if endereco < 0x8000 {
        return None;
    }
    if rom.cabecalho.mapper == 2 && local.endereco < 0xc000 && endereco >= 0xc000 {
        return Some(Local { banco: ultimo_banco(rom), endereco });
    }
    if matches!(rom.cabecalho.mapper, 0 | 3) && rom.prg.len() == 16 * 1024 {
        return Some(Local { banco: 0, endereco: endereco | 0x4000 });
    }
    Some(Local { banco: local.banco, endereco })
}

pub fn deslocamento_prg(local: Local) -> usize {
    local.banco as usize * 16 * 1024 + (local.endereco as usize & 0x3fff)
}

fn byte_em(rom: &Rom, local: Local) -> u8 {
    rom.prg[deslocamento_prg(local)]
}

/// Le u16 da PRG no contexto de `origem` (tabela na janela comutavel
/// le do banco da origem; sem origem, do local canonico).
fn ler_u16_de(rom: &Rom, origem: Option<Local>, endereco: u16) -> Option<u16> {
    let locais = match origem {
        Some(origem) => locais_de_alvo(rom, origem, endereco),
        None => locais_de_endereco(rom, endereco),
    };
    let baixo = *locais.first()?;
    let alto = local_deslocado(rom, baixo, 1)?;
    // Bug de pagina do JMP indireto e tratado por quem chama; aqui a
    // leitura sequencial atravessa a janela pelo local deslocado.
    Some(u16::from_le_bytes([byte_em(rom, baixo), byte_em(rom, alto)]))
}

pub fn instrucao_em(rom: &Rom, endereco: u16) -> Result<(Local, Instrucao), Erro> {
    validar(rom)?;
    let local = local_de_endereco(rom, endereco).ok_or(Erro::EnderecoForaDaRom(endereco))?;
    Ok((local, instrucao_em_local(rom, local)?))
}

/// Decodifica a instrucao num local fisico exato (banco + endereco).
pub fn instrucao_em_local(rom: &Rom, local: Local) -> Result<Instrucao, Erro> {
    validar(rom)?;
    if local.endereco < 0x8000 {
        return Err(Erro::EnderecoForaDaRom(local.endereco));
    }
    let mut bytes = Vec::with_capacity(3);
    for i in 0..3u16 {
        match local_deslocado(rom, local, i) {
            Some(l) => bytes.push(byte_em(rom, l)),
            None => break,
        }
    }
    mos6502::decodificar(&bytes).map_err(Erro::Decodificacao)
}

struct Sucessor {
    tipo: TipoAresta,
    alvo_cpu: Option<u16>,
}

/// Resolve `JMP (ponteiro)` quando o ponteiro e constante na PRG: o alvo
/// esta escrito no ROM e pode ser seguido estaticamente, com o bug de
/// pagina do 6502 original (o byte alto vem do inicio da mesma pagina).
/// Ponteiro fora da PRG (RAM/pagina zero) e dinamico: devolve `None`.
fn alvo_indireto_constante_de(rom: &Rom, origem: Option<Local>, ponteiro: u16) -> Option<u16> {
    if ponteiro < 0x8000 {
        return None;
    }
    let locais = match origem {
        Some(origem) => locais_de_alvo(rom, origem, ponteiro),
        None => locais_de_endereco(rom, ponteiro),
    };
    let baixo_local = *locais.first()?;
    let baixo = byte_em(rom, baixo_local);
    let endereco_alto = (ponteiro & 0xff00) | (ponteiro.wrapping_add(1) & 0x00ff);
    let alto_local = Local { banco: baixo_local.banco, endereco: endereco_alto };
    let alto = byte_em(rom, alto_local);
    Some(u16::from_le_bytes([baixo, alto]))
}

fn sucessores(rom: &Rom, local: Local, instrucao: &Instrucao) -> Vec<Sucessor> {
    let seguinte = local.endereco.wrapping_add(instrucao.tamanho as u16);
    let sequencia = Sucessor { tipo: TipoAresta::Sequencia, alvo_cpu: Some(seguinte) };
    match instrucao.mnemonico {
        Mnemonico::Jmp => {
            if instrucao.modo == ModoEndereco::Indireto {
                vec![Sucessor {
                    tipo: TipoAresta::Salto,
                    alvo_cpu: alvo_indireto_constante_de(rom, Some(local), instrucao.operando),
                }]
            } else {
                vec![Sucessor { tipo: TipoAresta::Salto, alvo_cpu: Some(instrucao.operando) }]
            }
        }
        Mnemonico::Jsr => vec![
            Sucessor { tipo: TipoAresta::Chamada, alvo_cpu: Some(instrucao.operando) },
            sequencia,
        ],
        Mnemonico::Rts | Mnemonico::Rti => Vec::new(),
        // BRK empilha PC+2: o byte seguinte e assinatura e a continuacao
        // apos o RTI do manipulador e PC+2, que precisa ser descoberta.
        Mnemonico::Brk => vec![Sucessor {
            tipo: TipoAresta::Sequencia,
            alvo_cpu: Some(local.endereco.wrapping_add(2)),
        }],
        mnemonico if mnemonico.eh_desvio_condicional() => vec![
            Sucessor {
                tipo: TipoAresta::DesvioTomado,
                alvo_cpu: instrucao.destino_desvio(local.endereco),
            },
            Sucessor { tipo: TipoAresta::DesvioNaoTomado, alvo_cpu: Some(seguinte) },
        ],
        _ => vec![sequencia],
    }
}

pub fn descobrir(rom: &Rom) -> Result<Descoberta, Erro> {
    validar(rom)?;

    let mut resultado = Descoberta {
        total_prg: rom.prg.len(),
        ..Descoberta::default()
    };

    // Fila ordenada (BTreeSet): a mesma ROM gera sempre o mesmo relatorio,
    // byte a byte, sem depender de ordem de hash.
    let mut fila: BTreeSet<Local> = BTreeSet::new();

    for (nome, vetor) in [("NMI", 0xfffa), ("RESET", 0xfffc), ("IRQ/BRK", 0xfffe)] {
        // Vetores vivem no banco fixo/ultimo (UxROM, MMC1 em reset).
        let origem_vetor = Local { banco: ultimo_banco(rom), endereco: vetor };
        let alvo_vetor = ler_u16_de(rom, Some(origem_vetor), vetor);
        match alvo_vetor.and_then(|alvo| {
            locais_de_alvo(rom, origem_vetor, alvo)
                .into_iter()
                .next()
                .map(|l| (alvo, l))
        }) {
            Some((_, local)) => {
                resultado.entradas.push((nome, local));
                fila.insert(local);
            }
            None => {
                resultado.avisos.insert(format!(
                    "vetor {nome} em ${vetor:04X} nao aponta para a PRG ROM"
                ));
            }
        }
    }

    // Tabelas ja seguidas, para nao reprocessar a mesma a cada rodada.
    let mut tabelas_processadas: BTreeSet<(Local, u16)> = BTreeSet::new();

    // Descoberta e tabelas se alimentam: seguir uma tabela pode revelar
    // codigo novo com outra tabela. Repete ate estabilizar.
    loop {
    while let Some(local) = fila.iter().next().copied() {
        fila.remove(&local);
        if resultado.instrucoes.contains_key(&local) {
            continue;
        }
        if resultado.bytes_codigo.contains(&deslocamento_prg(local)) {
            // Alguem salta para o meio de uma instrucao ja decodificada.
            // Nao resolvemos sozinhos: isso e conflito para revisao.
            resultado.conflitos_sobreposicao.insert(local);
            continue;
        }

        let instrucao = match instrucao_em_local(rom, local) {
            Ok(instrucao) => instrucao,
            Err(erro) => {
                resultado
                    .avisos
                    .insert(format!("{local}: {erro}; caminho encerrado aqui"));
                continue;
            }
        };

        for i in 0..instrucao.tamanho as u16 {
            if let Some(parte) = local_deslocado(rom, local, i) {
                resultado.bytes_codigo.insert(deslocamento_prg(parte));
            }
        }
        resultado.instrucoes.insert(local, instrucao);

        if instrucao.mnemonico == Mnemonico::Jmp
            && instrucao.modo == ModoEndereco::Indireto
            && alvo_indireto_constante_de(rom, Some(local), instrucao.operando).is_none()
        {
            resultado.saltos_indiretos_nao_resolvidos.insert(local);
        }
        if instrucao.mnemonico == Mnemonico::Brk {
            resultado.avisos.insert(format!(
                "{local}: BRK encontrado; o byte seguinte e assinatura, nao codigo"
            ));
        }

        for sucessor in sucessores(rom, local, &instrucao) {
            match sucessor.alvo_cpu {
                Some(alvo) => {
                    // Sequencia atravessa a janela pelo local fisico;
                    // controle usa locais_de_alvo (ambiguo = todos os
                    // bancos comutaveis, sobre-aproximacao declarada).
                    let destinos = if sucessor.tipo == TipoAresta::Sequencia {
                        let desloc = alvo.wrapping_sub(local.endereco);
                        local_deslocado(rom, local, desloc).into_iter().collect::<Vec<_>>()
                    } else {
                        locais_de_alvo(rom, local, alvo)
                    };
                    if destinos.is_empty() {
                        resultado.alvos_fora_da_rom.insert((local, alvo));
                    }
                    for destino in destinos {
                        if sucessor.tipo == TipoAresta::Chamada {
                            resultado.funcoes.insert(destino);
                        }
                        if !resultado.instrucoes.contains_key(&destino) {
                            fila.insert(destino);
                        }
                    }
                }
                None => {
                    if sucessor.tipo != TipoAresta::Salto {
                        resultado.avisos.insert(format!(
                            "{local}: destino de desvio fora do espaco de 16 bits"
                        ));
                    }
                }
            }
        }
    }

    // Segue as entradas das tabelas detectadas nesta rodada.
    let candidatos = detectar_tabelas_salto(rom, &resultado);
    for candidato in &candidatos {
        if !tabelas_processadas.insert((candidato.local, candidato.tabela)) {
            continue;
        }
        let seguidas = seguir_tabela_salto(rom, candidato, &mut resultado, &mut fila);
        if seguidas > 0 {
            resultado.avisos.insert(format!(
                "{}: tabela de salto ({}) em ${:04X} seguida: {seguidas} entrada(s)",
                candidato.local, candidato.idioma, candidato.tabela
            ));
        }
    }
    resultado.candidatos_tabela_salto = candidatos;
    if fila.is_empty() {
        break;
    }
    }

    resultado.blocos = montar_blocos(rom, &resultado);
    Ok(resultado)
}

/// Segue as entradas de uma tabela de salto detectada, enfileirando cada
/// alvo valido como codigo. No truque do RTS a entrada guarda endereco-1
/// (o RTS soma 1 ao retornar); no ponteiro de pagina zero, o endereco
/// direto. Para na primeira entrada fora da ROM, que nao decodifica como
/// instrucao, ou no limite de 256 entradas: o numero real de entradas e
/// desconhecido, entao a tabela termina onde os dados deixam de parecer
/// enderecos de codigo. Devolve quantas entradas foram seguidas.
fn seguir_tabela_salto(
    rom: &Rom,
    candidato: &CandidatoTabelaSalto,
    resultado: &mut Descoberta,
    fila: &mut BTreeSet<Local>,
) -> usize {
    let mut seguidas = 0;
    for indice in 0..256u16 {
        let endereco_entrada = candidato.tabela.wrapping_add(indice * 2);
        let Some(valor) = ler_u16_de(rom, Some(candidato.local), endereco_entrada) else {
            break;
        };
        let alvo = if candidato.idioma == "truque do RTS" {
            valor.wrapping_add(1)
        } else {
            valor
        };
        let destinos = locais_de_alvo(rom, candidato.local, alvo);
        if destinos.is_empty()
            || destinos.iter().all(|destino| instrucao_em_local(rom, *destino).is_err())
        {
            break;
        }
        for destino in destinos {
            if instrucao_em_local(rom, destino).is_err() {
                continue;
            }
            resultado.funcoes.insert(destino);
            if !resultado.instrucoes.contains_key(&destino) {
                fila.insert(destino);
            }
        }
        seguidas += 1;
    }
    seguidas
}

/// Detecta os dois idiomas classicos de tabela de salto. O candidato entra
/// no relatorio e as entradas sao seguidas por `seguir_tabela_salto`.
fn detectar_tabelas_salto(rom: &Rom, descoberta: &Descoberta) -> Vec<CandidatoTabelaSalto> {
    let locais: Vec<Local> = descoberta.instrucoes.keys().copied().collect();
    let mut candidatos = Vec::new();

    let instrucao = |indice: usize| descoberta.instrucoes[&locais[indice]];
    let contiguas = |inicio: usize, quantidade: usize| {
        (0..quantidade - 1).all(|i| {
            let atual = locais[inicio + i];
            let proxima = locais[inicio + i + 1];
            atual.banco == proxima.banco
                && atual.endereco + instrucao(inicio + i).tamanho as u16 == proxima.endereco
        })
    };

    for i in 0..locais.len().saturating_sub(4) {
        if !contiguas(i, 5) {
            continue;
        }
        let (a, b, c, d, e) = (instrucao(i), instrucao(i + 1), instrucao(i + 2), instrucao(i + 3), instrucao(i + 4));

        // LDA tab+1,X / PHA / LDA tab,X / PHA / RTS
        if a.mnemonico == Mnemonico::Lda
            && a.modo == ModoEndereco::AbsolutoX
            && b.mnemonico == Mnemonico::Pha
            && c.mnemonico == Mnemonico::Lda
            && c.modo == ModoEndereco::AbsolutoX
            && d.mnemonico == Mnemonico::Pha
            && e.mnemonico == Mnemonico::Rts
            && a.operando == c.operando.wrapping_add(1)
        {
            candidatos.push(CandidatoTabelaSalto {
                local: locais[i],
                tabela: c.operando,
                idioma: "truque do RTS",
            });
        }

        // LDA tab,X / STA ptr / LDA tab+1,X / STA ptr+1 / JMP (ptr)
        if a.mnemonico == Mnemonico::Lda
            && a.modo == ModoEndereco::AbsolutoX
            && b.mnemonico == Mnemonico::Sta
            && b.modo == ModoEndereco::PaginaZero
            && c.mnemonico == Mnemonico::Lda
            && c.modo == ModoEndereco::AbsolutoX
            && c.operando == a.operando.wrapping_add(1)
            && d.mnemonico == Mnemonico::Sta
            && d.modo == ModoEndereco::PaginaZero
            && d.operando == b.operando.wrapping_add(1)
            && e.mnemonico == Mnemonico::Jmp
            && e.modo == ModoEndereco::Indireto
            && e.operando == b.operando
        {
            candidatos.push(CandidatoTabelaSalto {
                local: locais[i],
                tabela: a.operando,
                idioma: "ponteiro na pagina zero",
            });
        }
    }
    // LDA tab,Y / STA ptr / INY / LDA tab,Y / STA ptr+1 / JMP (ptr)
    // (e a variante com X/INX). E o idioma do Antarctic Adventure em
    // $E37F: sem segui-lo, o alvo $E43E so aparecia no fim da partida
    // e o jogo caia na armadilha do despachante (tela branca no
    // emulador real, porque a tela vermelha da armadilha falhava).
    for i in 0..locais.len().saturating_sub(5) {
        if !contiguas(i, 6) {
            continue;
        }
        let v: Vec<Instrucao> = (0..6).map(|k| instrucao(i + k)).collect();
        let (modo, incremento) = if v[2].mnemonico == Mnemonico::Iny {
            (ModoEndereco::AbsolutoY, Mnemonico::Iny)
        } else {
            (ModoEndereco::AbsolutoX, Mnemonico::Inx)
        };
        if v[0].mnemonico == Mnemonico::Lda
            && v[0].modo == modo
            && v[1].mnemonico == Mnemonico::Sta
            && v[1].modo == ModoEndereco::PaginaZero
            && v[2].mnemonico == incremento
            && v[3].mnemonico == Mnemonico::Lda
            && v[3].modo == modo
            && v[3].operando == v[0].operando
            && v[4].mnemonico == Mnemonico::Sta
            && v[4].modo == ModoEndereco::PaginaZero
            && v[4].operando == v[1].operando.wrapping_add(1)
            && v[5].mnemonico == Mnemonico::Jmp
            && v[5].modo == ModoEndereco::Indireto
            && v[5].operando == v[1].operando
        {
            candidatos.push(CandidatoTabelaSalto {
                local: locais[i],
                tabela: v[0].operando,
                idioma: "ponteiro indexado",
            });
        }
    }
    // Despachante generico (padrao Konami): a rotina faz
    // ASL A / TAY / LDA (zp),Y / STA zp2 / INY / LDA (zp),Y /
    // STA zp2+1 / JMP (zp2), e quem chama carrega o ponteiro da
    // tabela com LDA tab / STA zp / LDA tab+1 / STA zp+1 e salta
    // para o despachante. A tabela fica no endereco guardado em tab.
    let mut despachantes: Vec<(Local, u16)> = Vec::new();
    for i in 0..locais.len().saturating_sub(7) {
        if !contiguas(i, 8) {
            continue;
        }
        let v: Vec<Instrucao> = (0..8).map(|k| instrucao(i + k)).collect();
        if v[0].mnemonico == Mnemonico::Asl
            && v[0].modo == ModoEndereco::Acumulador
            && v[1].mnemonico == Mnemonico::Tay
            && v[2].mnemonico == Mnemonico::Lda
            && v[2].modo == ModoEndereco::IndiretoY
            && v[3].mnemonico == Mnemonico::Sta
            && v[3].modo == ModoEndereco::PaginaZero
            && v[4].mnemonico == Mnemonico::Iny
            && v[5].mnemonico == Mnemonico::Lda
            && v[5].modo == ModoEndereco::IndiretoY
            && v[5].operando == v[2].operando
            && v[6].mnemonico == Mnemonico::Sta
            && v[6].modo == ModoEndereco::PaginaZero
            && v[6].operando == v[3].operando.wrapping_add(1)
            && v[7].mnemonico == Mnemonico::Jmp
            && v[7].modo == ModoEndereco::Indireto
            && v[7].operando == v[3].operando
        {
            despachantes.push((locais[i], v[2].operando));
        }
    }
    for (despachante, zp) in despachantes {
        for i in 0..locais.len().saturating_sub(4) {
            if !contiguas(i, 5) {
                continue;
            }
            let (a, b, c, d, e) = (instrucao(i), instrucao(i + 1), instrucao(i + 2), instrucao(i + 3), instrucao(i + 4));
            // LDA tab / STA zp / LDA tab+1 / STA zp+1 / (LDA indice)? /
            // JMP ou JSR despachante (o Antarctic Adventure chama via
            // JSR em $F408; so aceitar JMP perdia a tabela inteira).
            let eh_salto = |ins: Instrucao| {
                (ins.mnemonico == Mnemonico::Jmp || ins.mnemonico == Mnemonico::Jsr)
                    && ins.modo == ModoEndereco::Absoluto
            };
            let salto = if eh_salto(e) {
                Some(e.operando)
            } else if i + 5 < locais.len() && contiguas(i, 6) {
                let f = instrucao(i + 5);
                if eh_salto(f) {
                    Some(f.operando)
                } else {
                    None
                }
            } else {
                None
            };
            if a.mnemonico == Mnemonico::Lda
                && a.modo == ModoEndereco::Absoluto
                && b.mnemonico == Mnemonico::Sta
                && b.modo == ModoEndereco::PaginaZero
                && b.operando == zp
                && c.mnemonico == Mnemonico::Lda
                && c.modo == ModoEndereco::Absoluto
                && c.operando == a.operando.wrapping_add(1)
                && d.mnemonico == Mnemonico::Sta
                && d.modo == ModoEndereco::PaginaZero
                && d.operando == zp.wrapping_add(1)
                && salto == Some(despachante.endereco)
            {
                if let Some(tabela) = ler_u16_de(rom, Some(locais[i]), a.operando) {
                    candidatos.push(CandidatoTabelaSalto {
                        local: locais[i],
                        tabela,
                        idioma: "despachante generico",
                    });
                }
            }
        }
    }
    candidatos
}

fn montar_blocos(rom: &Rom, descoberta: &Descoberta) -> Vec<Bloco> {
    let mut lideres: BTreeSet<Local> = descoberta.entradas.iter().map(|(_, local)| *local).collect();
    lideres.extend(descoberta.funcoes.iter().copied());
    for (local, instrucao) in &descoberta.instrucoes {
        for sucessor in sucessores(rom, *local, instrucao) {
            // Sequencia comum nao abre bloco; so a continuacao depois de
            // um JSR e lider (o desvio nao tomado ja entra pelo seu tipo).
            let abre_bloco = sucessor.tipo != TipoAresta::Sequencia
                || instrucao.mnemonico == Mnemonico::Jsr;
            if !abre_bloco {
                continue;
            }
            if let Some(alvo) = sucessor.alvo_cpu {
                for destino in locais_de_alvo(rom, *local, alvo) {
                    if descoberta.instrucoes.contains_key(&destino) {
                        lideres.insert(destino);
                    }
                }
            }
        }
    }

    let mut blocos: Vec<Bloco> = Vec::new();
    let mut anterior: Option<(Local, Instrucao)> = None;
    for (local, instrucao) in &descoberta.instrucoes {
        let contiguo = anterior.is_some_and(|(local_anterior, instrucao_anterior)| {
            local_deslocado(rom, local_anterior, instrucao_anterior.tamanho as u16)
                == Some(*local)
        });
        if !contiguo || lideres.contains(local) || blocos.is_empty() {
            blocos.push(Bloco {
                inicio: *local,
                instrucoes: Vec::new(),
                sucessores: Vec::new(),
            });
        }
        blocos.last_mut().unwrap().instrucoes.push(*local);
        anterior = Some((*local, *instrucao));
    }

    for bloco in &mut blocos {
        let ultimo = *bloco.instrucoes.last().unwrap();
        let instrucao = descoberta.instrucoes[&ultimo];
        let mut vistos = BTreeSet::new();
        for sucessor in sucessores(rom, ultimo, &instrucao) {
            if let Some(alvo) = sucessor.alvo_cpu {
                let destinos = if sucessor.tipo == TipoAresta::Sequencia {
                    let desloc = alvo.wrapping_sub(ultimo.endereco);
                    local_deslocado(rom, ultimo, desloc).into_iter().collect::<Vec<_>>()
                } else {
                    locais_de_alvo(rom, ultimo, alvo)
                };
                for destino in destinos {
                    if descoberta.instrucoes.contains_key(&destino)
                        && vistos.insert((sucessor.tipo, destino))
                    {
                        bloco.sucessores.push((sucessor.tipo, destino));
                    }
                }
            }
        }
    }
    blocos
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rom_com_programa(prg: Vec<u8>, mapper: u16) -> Rom {
        let mut cabecalho = vec![0u8; 16];
        cabecalho[0..4].copy_from_slice(b"NES\x1a");
        cabecalho[4] = (prg.len() / (16 * 1024)) as u8;
        cabecalho[6] = ((mapper & 0x0f) as u8) << 4;
        cabecalho[7] = (mapper & 0xf0) as u8;
        let mut bytes = cabecalho;
        bytes.extend_from_slice(&prg);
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

    #[test]
    fn descobre_codigo_funcao_e_blocos() {
        let mut prg = vec![0u8; 32 * 1024];
        por(&mut prg, 0xc000, &[0x78]); // SEI
        por(&mut prg, 0xc001, &[0x20, 0x10, 0xc0]); // JSR $C010
        por(&mut prg, 0xc004, &[0x4c, 0x04, 0xc0]); // JMP $C004
        por(&mut prg, 0xc010, &[0xa9, 0x42, 0x85, 0x10, 0x60]); // LDA #$42; STA $10; RTS
        por(&mut prg, 0xc020, &[0x40]); // RTI
        vetores(&mut prg, 0xc020, 0xc000, 0xc020);

        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.instrucoes.len(), 7);
        assert_eq!(descoberta.bytes_codigo.len(), 13);
        assert!(descoberta.funcoes.contains(&Local { banco: 1, endereco: 0xc010 }));
        assert!(descoberta.saltos_indiretos_nao_resolvidos.is_empty());
        assert_eq!(descoberta.blocos.len(), 4);
    }

    #[test]
    fn salto_indireto_fica_nao_resolvido() {
        let mut prg = vec![0u8; 32 * 1024];
        por(&mut prg, 0xc000, &[0x6c, 0x10, 0x00]); // JMP ($0010)
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.saltos_indiretos_nao_resolvidos.len(), 1);
    }

    #[test]
    fn detecta_truque_do_rts_e_para_em_alvo_fora_da_rom() {
        let mut prg = vec![0u8; 32 * 1024];
        // LDA $C101,X / PHA / LDA $C100,X / PHA / RTS
        por(&mut prg, 0xc000, &[0xbd, 0x01, 0xc1, 0x48, 0xbd, 0x00, 0xc1, 0x48, 0x60]);
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.candidatos_tabela_salto.len(), 1);
        assert_eq!(descoberta.candidatos_tabela_salto[0].tabela, 0xc100);
    }

    #[test]
    fn segue_tabela_do_truque_do_rts() {
        let mut prg = vec![0u8; 32 * 1024];
        // LDA $C101,X / PHA / LDA $C100,X / PHA / RTS
        por(&mut prg, 0xc000, &[0xbd, 0x01, 0xc1, 0x48, 0xbd, 0x00, 0xc1, 0x48, 0x60]);
        // Tabela em $C100: entradas guardam endereco-1; a terceira e
        // $0000, fora da ROM, e encerra a tabela.
        por(&mut prg, 0xc100, &[0x00, 0xc2, 0x0f, 0xc2, 0x00, 0x00]);
        por(&mut prg, 0xc201, &[0xa9, 0x01, 0x60]); // LDA #$01; RTS
        por(&mut prg, 0xc210, &[0xa9, 0x02, 0x60]); // LDA #$02; RTS
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.candidatos_tabela_salto.len(), 1);
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc201 }));
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc210 }));
        assert!(descoberta
            .funcoes
            .contains(&Local { banco: 1, endereco: 0xc201 }));
    }

    #[test]
    fn segue_tabela_de_ponteiro_na_pagina_zero() {
        let mut prg = vec![0u8; 32 * 1024];
        // LDA $C100,X / STA $10 / LDA $C101,X / STA $11 / JMP ($0010)
        // (tabela guarda endereco direto; idioma detectado pela forma
        // LDA tab,X / STA ptr / LDA tab+1,X / STA ptr+1 / JMP (ptr))
        por(
            &mut prg,
            0xc000,
            &[
                0xbd, 0x00, 0xc1, 0x85, 0x10, 0xbd, 0x01, 0xc1, 0x85, 0x11, 0x6c, 0x10,
                0x00,
            ],
        );
        por(&mut prg, 0xc100, &[0x00, 0xc3, 0x10, 0xc3, 0x00, 0x00]);
        por(&mut prg, 0xc300, &[0xa9, 0x03, 0x60]);
        por(&mut prg, 0xc310, &[0xa9, 0x04, 0x60]);
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.candidatos_tabela_salto.len(), 1);
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc300 }));
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc310 }));
        // O JMP ($0010) em si continua dinamico: ponteiro na RAM.
        assert_eq!(descoberta.saltos_indiretos_nao_resolvidos.len(), 1);
    }

    #[test]
    fn segue_tabela_de_ponteiro_indexado() {
        let mut prg = vec![0u8; 32 * 1024];
        // LDA $C100,Y / STA $80 / INY / LDA $C100,Y / STA $81 / JMP ($0080)
        // (idioma do Antarctic Adventure em $E37F, tabela em $E38D)
        por(
            &mut prg,
            0xc000,
            &[
                0xb9, 0x00, 0xc1, 0x85, 0x80, 0xc8, 0xb9, 0x00, 0xc1, 0x85, 0x81, 0x6c,
                0x80, 0x00,
            ],
        );
        por(&mut prg, 0xc100, &[0x00, 0xc3, 0x10, 0xc3, 0x00, 0x00]);
        por(&mut prg, 0xc300, &[0xa9, 0x05, 0x60]);
        por(&mut prg, 0xc310, &[0xa9, 0x06, 0x60]);
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.candidatos_tabela_salto.len(), 1);
        assert_eq!(descoberta.candidatos_tabela_salto[0].tabela, 0xc100);
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc300 }));
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc310 }));
    }

    #[test]
    fn tabela_seguida_pode_revelar_outra_tabela() {
        let mut prg = vec![0u8; 32 * 1024];
        // Despachante 1 (truque do RTS) -> tabela $C100 -> $C200.
        por(&mut prg, 0xc000, &[0xbd, 0x01, 0xc1, 0x48, 0xbd, 0x00, 0xc1, 0x48, 0x60]);
        por(&mut prg, 0xc100, &[0xff, 0xc1, 0x00, 0x00]); // $C200-1, fim
        // Em $C200 mora o despachante 2, so descoberto via tabela 1.
        por(&mut prg, 0xc200, &[0xbd, 0x01, 0xc4, 0x48, 0xbd, 0x00, 0xc4, 0x48, 0x60]);
        por(&mut prg, 0xc400, &[0xff, 0xc4, 0x00, 0x00]); // $C500-1, fim
        por(&mut prg, 0xc500, &[0xa9, 0x09, 0x60]);
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert_eq!(descoberta.candidatos_tabela_salto.len(), 2);
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc500 }));
    }

    #[test]
    fn jmp_indireto_com_ponteiro_constante_e_resolvido() {
        let mut prg = vec![0u8; 32 * 1024];
        por(&mut prg, 0xc000, &[0x6c, 0x00, 0xc1]); // JMP ($C100)
        por(&mut prg, 0xc100, &[0x00, 0xc2]); // ponteiro -> $C200
        por(&mut prg, 0xc200, &[0xa9, 0x42, 0x4c, 0x02, 0xc2]); // LDA #$42; JMP $C202
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert!(descoberta.saltos_indiretos_nao_resolvidos.is_empty());
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc200 }));
    }

    #[test]
    fn jmp_indireto_constante_respeita_bug_de_pagina() {
        let mut prg = vec![0u8; 32 * 1024];
        por(&mut prg, 0xc000, &[0x6c, 0xff, 0xc1]); // JMP ($C1FF)
        // Byte baixo em $C1FF; byte alto vem de $C100 (bug de pagina),
        // nao de $C200.
        por(&mut prg, 0xc1ff, &[0x00]);
        por(&mut prg, 0xc100, &[0xc3]);
        por(&mut prg, 0xc200, &[0x99]); // isca: alto errado apontaria $9900
        por(&mut prg, 0xc300, &[0x60]); // RTS no alvo certo $C300
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert!(descoberta.saltos_indiretos_nao_resolvidos.is_empty());
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc300 }));
    }

    #[test]
    fn brk_descobre_continuacao_em_pc_mais_2() {
        let mut prg = vec![0u8; 32 * 1024];
        por(&mut prg, 0xc000, &[0x00, 0xea]); // BRK + byte de assinatura
        por(&mut prg, 0xc002, &[0xa9, 0x07, 0x4c, 0x04, 0xc0]); // LDA #$07; JMP $C004
        por(&mut prg, 0xc020, &[0x40]); // RTI (manipulador IRQ/BRK)
        vetores(&mut prg, 0xc020, 0xc000, 0xc020);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc002 }));
        assert!(!descoberta
            .instrucoes
            .contains_key(&Local { banco: 1, endereco: 0xc001 }));
    }

    #[test]
    fn nrom_16k_canoniza_espelho() {
        let mut prg = vec![0u8; 16 * 1024];
        prg[0] = 0x78; // SEI em $8000 e em $C000 (espelho)
        prg[1] = 0x4c;
        prg[2] = 0x01;
        prg[3] = 0xc0; // JMP $C001 (para si mesmo, na janela alta)
        // RESET aponta para $8000, espelho de $C000.
        vetores(&mut prg, 0x8000, 0x8000, 0x8000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert!(descoberta
            .instrucoes
            .contains_key(&Local { banco: 0, endereco: 0xc000 }));
        assert_eq!(descoberta.bytes_codigo.len(), 4);
    }

    #[test]
    fn mapper_nao_suportado_e_erro_claro() {
        let prg = vec![0u8; 32 * 1024];
        let erro = descobrir(&rom_com_programa(prg, 4)).unwrap_err();
        assert!(matches!(erro, Erro::MapperNaoSuportado { mapper: 4, .. }));
    }
    #[test]
    fn segue_tabela_do_despachante_generico() {
        // Padrao do Antarctic Adventure: chamador carrega ponteiro da
        // tabela e salta para o despachante ASL/TAY/LDA (zp),Y/JMP (zp2).
        let mut prg = vec![0u8; 32 * 1024];
        // Chamador $C000: LDA $C100; STA $80; LDA $C101; STA $81;
        // LDA $00; JMP $C020
        por(&mut prg, 0xc000, &[0xad, 0x00, 0xc1, 0x85, 0x80, 0xad, 0x01, 0xc1, 0x85, 0x81, 0xa5, 0x00, 0x4c, 0x20, 0xc0]);
        // Despachante $C020: ASL A; TAY; LDA ($80),Y; STA $82; INY;
        // LDA ($80),Y; STA $83; JMP ($0082)
        por(&mut prg, 0xc020, &[0x0a, 0xa8, 0xb1, 0x80, 0x85, 0x82, 0xc8, 0xb1, 0x80, 0x85, 0x83, 0x6c, 0x82, 0x00]);
        // Ponteiro em $C100 -> tabela $C110; entradas $C030 e $C040.
        por(&mut prg, 0xc100, &[0x10, 0xc1]);
        por(&mut prg, 0xc110, &[0x30, 0xc0, 0x40, 0xc0, 0x00, 0x00]);
        por(&mut prg, 0xc030, &[0xa9, 0x01, 0x60]); // LDA #$01; RTS
        por(&mut prg, 0xc040, &[0xa9, 0x02, 0x60]); // LDA #$02; RTS
        vetores(&mut prg, 0xc000, 0xc000, 0xc000);
        let descoberta = descobrir(&rom_com_programa(prg, 0)).unwrap();
        assert!(descoberta.instrucoes.contains_key(&Local { banco: 1, endereco: 0xc030 }));
        assert!(descoberta.instrucoes.contains_key(&Local { banco: 1, endereco: 0xc040 }));
        assert!(descoberta
            .candidatos_tabela_salto
            .iter()
            .any(|c| c.idioma == "despachante generico" && c.tabela == 0xc110));
    }
}
