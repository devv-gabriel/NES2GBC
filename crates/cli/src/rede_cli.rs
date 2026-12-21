// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Etapa 15 (frente A): corpus de traces reais rotulados, autotreino
//! por ROM junto do perfil e canal de relato de problema.
//!
//! Contrato com a GUI (declarado em docs/rede-neural-curriculo.md):
//! - `rede treinar <rom.nes> [--perfil <arquivo.perfil>] [--quadros N]`
//! - `rede estado <rom.nes> [--perfil <arquivo.perfil>]`
//! - `rede exportar <rom.nes> <saida.perfil>`
//! - `rede importar <rom.nes> <entrada.perfil>`
//! - `rede trace <rom.nes> [--quadros N]` (leave-one-ROM-out)
//! - `relato registrar <rom.nes> --categoria <chave> --descricao <texto>
//!    [--momento <texto>] [--anexo <arquivo>] [--perfil ...]`
//! - `relato listar <rom.nes> [--perfil ...]`
//! - `relato estado <rom.nes> <id> <estado> [--perfil ...]`
//! Saída parseável: `rede.<frente>: ... precisao X% (regra Y%)` e
//! `problema.<categoria>: estado=<estado> <detalhe>`.
//! Estado local: companheiro `<perfil>.rede` ou, sem --perfil,
//! `<rom>.perfil.rede` ao lado da ROM. Tudo 100% local; a rede
//! propõe, a prova determinística dispõe; precisão abaixo da regra
//! volta ao determinístico e declara.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use mos6502::{Mnemonico, ModoEndereco};
use rede_neural::curriculo::{
    caracteristicas_bloco, classificar_por_regra, gerar_corpus, precisao_em,
    ClassificadorFrente, Exemplo, Frente, CARACTERISTICAS,
};
use semantica::Efeito;

// ---------------------------------------------------------------------------
// Corpus de trace real rotulado
// ---------------------------------------------------------------------------

pub struct CorpusRom {
    pub nome: String,
    pub crc: u32,
    pub mapper: u16,
    pub quadros: u64,
    pub instrucoes_executadas: u64,
    /// Exemplos por nome de frente (só as 7 originais têm trace).
    pub por_frente: BTreeMap<&'static str, Vec<Exemplo>>,
}

fn exemplo(caracteristicas: [f64; CARACTERISTICAS], classe: usize) -> Exemplo {
    Exemplo { caracteristicas, classe, familia: 0 }
}

fn fracao(parte: usize, total: usize) -> f64 {
    if total == 0 { 0.0 } else { parte as f64 / total as f64 }
}

/// Executa o oráculo na ROM e rotula exemplos das 7 frentes originais
/// a partir do observado: PC executado = código, bloco não executado
/// = dado (subclasse por heurística declarada), alvos de salto
/// observados, papel de rotina pelo efeito dominante, scroll/APU por
/// janela de quadros. Rótulo fraco declarado: onde o trace não
/// registra o acesso (RAM), usa-se referência estática ponderada
/// pela execução do sítio.
pub fn extrair_corpus_trace(
    nome: &str,
    rom: &ines::Rom,
    quadros: u64,
) -> Result<CorpusRom, String> {
    let descoberta = descobrir::descobrir(rom).map_err(|e| format!("descoberta: {e}"))?;
    let mut oraculo = semantica::oraculo::Oraculo::novo(rom)
        .map_err(|e| format!("oraculo recusou a ROM: {e}"))?;
    let referencias = oraculo.executar_quadros(quadros, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();

    let mut por_frente: BTreeMap<&'static str, Vec<Exemplo>> = BTreeMap::new();
    let executados_offset: BTreeSet<usize> = trace
        .executados_banco
        .iter()
        .map(|(banco, endereco)| {
            descobrir::deslocamento_prg(descobrir::Local { banco: *banco, endereco: *endereco })
        })
        .collect();
    // Instruções descobertas que de fato executaram.
    let executadas: Vec<(descobrir::Local, mos6502::Instrucao)> = descoberta
        .instrucoes
        .iter()
        .filter(|(local, _)| trace.executados_banco.contains(&(local.banco, local.endereco)))
        .map(|(local, instrucao)| (*local, *instrucao))
        .collect();

    // --- codigo_dado: blocos de 32 bytes da PRG ---
    {
        let mut exemplos = Vec::new();
        for inicio in (0..rom.prg.len()).step_by(32) {
            let fim = (inicio + 32).min(rom.prg.len());
            let bloco = &rom.prg[inicio..fim];
            let executados = (inicio..fim).filter(|o| executados_offset.contains(o)).count();
            if executados > 0 && executados < 8 {
                continue; // fronteira código/dado: ambíguo, fora do corpus
            }
            let c = caracteristicas_bloco(bloco);
            let classe = if executados >= 8 {
                0 // codigo (PC executado)
            } else if c[2] > 0.70 {
                2 // texto
            } else if c[1] > 0.45 && c[0] < 0.75 {
                1 // tabela_ponteiros
            } else if c[4] > 0.50 || c[3] > 0.40 {
                3 // grafico (zeros/repetição)
            } else if c[0] > 0.92 {
                6 // comprimido
            } else {
                5 // dados_fase (musica: sem rótulo confiável no trace)
            };
            exemplos.push(exemplo(c, classe));
        }
        por_frente.insert("codigo_dado", exemplos);
    }

    // --- saltos: sítios observados + negativos diretos ---
    {
        let mut exemplos = Vec::new();
        for ((banco, endereco), alvos) in &trace.saltos_indiretos_banco {
            let operando = descoberta
                .instrucoes
                .get(&descobrir::Local { banco: *banco, endereco: *endereco })
                .map(|i| i.operando)
                .unwrap_or(0);
            let classe = if operando >= 0x8000 { 0 } else { 1 };
            let alvos_prg = alvos.iter().filter(|a| **a >= 0x8000).count();
            exemplos.push(exemplo(
                [
                    1.0,
                    if operando >= 0x8000 { 1.0 } else { 0.0 },
                    if operando < 0x0100 { 1.0 } else { 0.0 },
                    (alvos.len() as f64 / 8.0).min(1.0),
                    fracao(alvos_prg, alvos.len()),
                    0.0, 0.0, 0.0, 1.0,
                    (*endereco as f64) / 65535.0,
                    (operando as f64) / 65535.0,
                    (*banco as f64 / 16.0).min(1.0),
                    0.0, 0.0,
                ],
                classe,
            ));
        }
        // RTS-trick: PLA, PLA, RTS executados em sequência.
        let sequencia: Vec<Mnemonico> =
            executadas.iter().map(|(_, i)| i.mnemonico).collect();
        for janela in sequencia.windows(3) {
            if janela == [Mnemonico::Pla, Mnemonico::Pla, Mnemonico::Rts] {
                exemplos.push(exemplo(
                    [0.0, 0.0, 0.0, 0.1, 1.0, 1.0, 1.0, 0.0, 0.0, 0.5, 0.0, 0.0, 1.0, 0.0],
                    2,
                ));
            }
        }
        // Código na RAM: PC executado abaixo de $8000.
        let ram = trace.executados.iter().filter(|e| **e < 0x8000).count();
        if ram > 0 {
            exemplos.push(exemplo(
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 1.0],
                3,
            ));
        }
        // Negativos: JMP/JSR diretos executados (amostra com passo).
        let diretos: Vec<_> = executadas
            .iter()
            .filter(|(_, i)| matches!(i.mnemonico, Mnemonico::Jmp | Mnemonico::Jsr)
                && i.modo == ModoEndereco::Absoluto)
            .collect();
        let passo = (diretos.len() / 200).max(1);
        for (local, instrucao) in diretos.iter().step_by(passo) {
            exemplos.push(exemplo(
                [
                    0.0, 1.0, 0.0, 0.125, 1.0, 0.0, 0.0,
                    if instrucao.mnemonico == Mnemonico::Jsr { 1.0 } else { 0.0 },
                    if instrucao.mnemonico == Mnemonico::Jmp { 1.0 } else { 0.0 },
                    (local.endereco as f64) / 65535.0,
                    (instrucao.operando as f64) / 65535.0,
                    (local.banco as f64 / 16.0).min(1.0),
                    0.0, 0.0,
                ],
                5, // nenhum
            ));
        }
        por_frente.insert("saltos", exemplos);
    }

    // --- flags: liveness estática sobre instruções executadas ---
    {
        let produtores = [
            Mnemonico::Adc, Mnemonico::Sbc, Mnemonico::Cmp, Mnemonico::Cpx,
            Mnemonico::Cpy, Mnemonico::And, Mnemonico::Ora, Mnemonico::Eor,
            Mnemonico::Lda, Mnemonico::Ldx, Mnemonico::Ldy, Mnemonico::Bit,
            Mnemonico::Asl, Mnemonico::Lsr, Mnemonico::Rol, Mnemonico::Ror,
            Mnemonico::Inc, Mnemonico::Dec, Mnemonico::Inx, Mnemonico::Iny,
            Mnemonico::Dex, Mnemonico::Dey, Mnemonico::Tax, Mnemonico::Tay,
            Mnemonico::Txa, Mnemonico::Tya,
        ];
        let mut exemplos = Vec::new();
        for (indice, (local, instrucao)) in executadas.iter().enumerate() {
            if !produtores.contains(&instrucao.mnemonico) {
                continue;
            }
            let (mut nz, mut carry, mut v) = (false, false, false);
            for (_, seguinte) in executadas.iter().skip(indice + 1).take(6) {
                match seguinte.mnemonico {
                    Mnemonico::Beq | Mnemonico::Bne | Mnemonico::Bmi | Mnemonico::Bpl => nz = true,
                    Mnemonico::Bcc | Mnemonico::Bcs => carry = true,
                    Mnemonico::Bvc | Mnemonico::Bvs => v = true,
                    Mnemonico::Php | Mnemonico::Rts | Mnemonico::Rti => break,
                    m if produtores.contains(&m) => break,
                    _ => {}
                }
            }
            let classe = match (nz, carry, v) {
                (false, false, false) => 0,
                (true, false, false) => 1,
                (true, true, false) => 2,
                (false, false, true) => 3,
                (true, false, true) => 4,
                _ => 5,
            };
            let mut c = [0.0; CARACTERISTICAS];
            c[0] = instrucao.codigo as f64 / 255.0;
            c[1] = instrucao.tamanho as f64 / 3.0;
            c[2] = if instrucao.modo == ModoEndereco::Imediato { 1.0 } else { 0.0 };
            c[3] = if matches!(instrucao.modo, ModoEndereco::PaginaZero
                | ModoEndereco::PaginaZeroX | ModoEndereco::PaginaZeroY) { 1.0 } else { 0.0 };
            c[4] = if matches!(instrucao.modo, ModoEndereco::Absoluto
                | ModoEndereco::AbsolutoX | ModoEndereco::AbsolutoY) { 1.0 } else { 0.0 };
            c[5] = (local.endereco as f64) / 65535.0;
            c[6] = if matches!(instrucao.mnemonico, Mnemonico::Adc | Mnemonico::Sbc) { 1.0 } else { 0.0 };
            c[7] = if matches!(instrucao.mnemonico, Mnemonico::Cmp | Mnemonico::Cpx | Mnemonico::Cpy) { 1.0 } else { 0.0 };
            c[8] = if matches!(instrucao.mnemonico, Mnemonico::Lda | Mnemonico::Ldx | Mnemonico::Ldy) { 1.0 } else { 0.0 };
            c[9] = if matches!(instrucao.mnemonico, Mnemonico::Asl | Mnemonico::Lsr
                | Mnemonico::Rol | Mnemonico::Ror) { 1.0 } else { 0.0 };
            c[10] = if instrucao.mnemonico == Mnemonico::Bit { 1.0 } else { 0.0 };
            c[11] = (instrucao.operando as f64) / 65535.0;
            c[12] = instrucao.ciclos as f64 / 7.0;
            c[13] = if instrucao.ciclo_extra_pagina { 1.0 } else { 0.0 };
            exemplos.push(exemplo(c, classe));
        }
        if exemplos.len() > 3000 {
            let passo = exemplos.len() / 3000 + 1;
            exemplos = exemplos.into_iter().step_by(passo).collect();
        }
        por_frente.insert("flags", exemplos);
    }

    // --- hram: referências RAM ponderadas pela execução do sítio ---
    {
        // endereco -> (leituras, escritas, peso)
        let mut refs: BTreeMap<u16, (f64, f64, f64)> = BTreeMap::new();
        for (local, instrucao) in &executadas {
            let endereco = match instrucao.modo {
                ModoEndereco::PaginaZero => Some(instrucao.operando),
                ModoEndereco::Absoluto if instrucao.operando < 0x0800 => {
                    Some(instrucao.operando)
                }
                _ => None,
            };
            let Some(endereco) = endereco else { continue };
            let peso = (*trace
                .contagem_banco
                .get(&(local.banco, local.endereco))
                .unwrap_or(&1) as f64)
                .ln_1p();
            let entrada = refs.entry(endereco).or_insert((0.0, 0.0, 0.0));
            if matches!(instrucao.mnemonico, Mnemonico::Sta | Mnemonico::Stx | Mnemonico::Sty) {
                entrada.1 += 1.0;
            } else {
                entrada.0 += 1.0;
            }
            entrada.2 += peso;
        }
        let mut pesos: Vec<f64> = refs.values().map(|r| r.2).collect();
        pesos.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let limiar = |q: f64| -> f64 {
            if pesos.is_empty() { 0.0 } else { pesos[((pesos.len() as f64 * q) as usize).min(pesos.len() - 1)] }
        };
        let (quente, morna) = (limiar(0.85), limiar(0.50));
        let exemplos = refs
            .iter()
            .map(|(endereco, (leituras, escritas, peso))| {
                let classe = if *peso >= quente && quente > morna {
                    0
                } else if *peso >= morna {
                    1
                } else {
                    2
                };
                exemplo(
                    [
                        *endereco as f64 / 2048.0,
                        if *endereco < 0x0100 { 1.0 } else { 0.0 },
                        (*endereco >> 8) as f64 / 8.0,
                        (peso / 20.0).min(1.0),
                        ((leituras + escritas) / 20.0).min(1.0),
                        fracao(*escritas as usize, (leituras + escritas) as usize),
                        fracao(*leituras as usize, (leituras + escritas) as usize),
                        if *endereco >= 0x0100 && *endereco < 0x0200 { 1.0 } else { 0.0 },
                        0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    ],
                    classe,
                )
            })
            .collect();
        por_frente.insert("hram", exemplos);
    }

    // --- rotinas: efeito dominante do corpo executado ---
    {
        let mut exemplos = Vec::new();
        let funcoes: Vec<descobrir::Local> = descoberta
            .funcoes
            .iter()
            .cloned()
            .filter(|f| trace.executados_banco.contains(&(f.banco, f.endereco)))
            .collect();
        for funcao in &funcoes {
            // Corpo contíguo da entrada até o primeiro RTS/RTI:
            // janela fixa misturava rotinas vizinhas e sujava o rótulo.
            let mut corpo: Vec<&mos6502::Instrucao> = Vec::new();
            let mut esperado = funcao.endereco;
            for (local, instrucao) in executadas.iter() {
                if local.banco != funcao.banco || local.endereco < funcao.endereco {
                    continue;
                }
                if local.endereco > esperado.saturating_add(16) && !corpo.is_empty() {
                    break;
                }
                corpo.push(instrucao);
                esperado = local.endereco.saturating_add(instrucao.tamanho as u16);
                if matches!(instrucao.mnemonico, Mnemonico::Rts | Mnemonico::Rti)
                    || corpo.len() >= 120
                {
                    break;
                }
            }
            if corpo.len() < 3 {
                continue;
            }
            let total = corpo.len();
            let conta = |pred: &dyn Fn(&mos6502::Instrucao) -> bool| {
                corpo.iter().filter(|i| pred(i)).count()
            };
            let escrita = |i: &mos6502::Instrucao| {
                matches!(i.mnemonico, Mnemonico::Sta | Mnemonico::Stx | Mnemonico::Sty)
            };
            let upload = conta(&|i| escrita(i) && matches!(i.operando, 0x2006 | 0x2007));
            let controle = conta(&|i| i.operando == 0x4016 && !escrita(i));
            let som = conta(&|i| escrita(i) && (0x4000..=0x4013).contains(&i.operando));
            let espera = conta(&|i| i.operando == 0x2002 && !escrita(i));
            let leitura_prg_indexada = conta(&|i| {
                i.operando >= 0x8000
                    && matches!(i.modo, ModoEndereco::AbsolutoX | ModoEndereco::AbsolutoY
                        | ModoEndereco::IndiretoY)
            });
            let desvios = conta(&|i| i.mnemonico.eh_desvio_condicional());
            let classe = if espera > 0 && total <= 12 {
                5
            } else if upload >= 2 && upload >= som {
                0
            } else if controle > 0 && controle >= som {
                1
            } else if som >= 2 {
                2
            } else if leitura_prg_indexada >= 2 && desvios >= 1 && upload == 0 {
                3
            } else {
                4
            };
            exemplos.push(exemplo(
                [
                    fracao(upload, total),
                    fracao(controle, total),
                    fracao(som, total),
                    fracao(leitura_prg_indexada, total),
                    fracao(desvios, total),
                    fracao(espera, total),
                    (total as f64 / 120.0).min(1.0),
                    fracao(conta(&|i| escrita(i)), total),
                    fracao(conta(&|i| i.modo == ModoEndereco::Imediato), total),
                    (funcao.endereco as f64) / 65535.0,
                    0.0, 0.0, 0.0, 0.0,
                ],
                classe,
            ));
        }
        por_frente.insert("rotinas", exemplos);
    }

    // --- camera_hud e audio: janelas de 30 quadros dos efeitos ---
    {
        let mut camera = Vec::new();
        let mut audio = Vec::new();
        let mut scroll_anterior: Option<(u8, u8)> = None;
        for janela in referencias.chunks(30) {
            let (mut escritas_scroll, mut mudancas_ctrl, mut escritas_dados, mut dma) =
                (0usize, 0usize, 0usize, 0usize);
            let mut scrolls: Vec<u8> = Vec::new();
            let (mut pulsos, mut triangulo, mut ruido, mut dmc, mut total_apu) =
                (0usize, 0usize, 0usize, 0usize, 0usize);
            let mut ctrl_anterior: Option<u8> = None;
            for quadro in janela {
                for efeito in &quadro.efeitos {
                    match efeito {
                        Efeito::EscritaPpu { registrador: 5, valor } => {
                            escritas_scroll += 1;
                            scrolls.push(*valor);
                        }
                        Efeito::EscritaPpu { registrador: 0, valor } => {
                            if ctrl_anterior != Some(*valor) {
                                mudancas_ctrl += 1;
                                ctrl_anterior = Some(*valor);
                            }
                        }
                        Efeito::EscritaPpu { registrador: 7, .. } => escritas_dados += 1,
                        Efeito::TransferirOam { .. } => dma += 1,
                        _ => {}
                    }
                }
                for (registrador, _) in &quadro.escritas_apu {
                    total_apu += 1;
                    match registrador {
                        0x4000..=0x4007 => pulsos += 1,
                        0x4008..=0x400b => triangulo += 1,
                        0x400c..=0x400f => ruido += 1,
                        0x4010..=0x4013 => dmc += 1,
                        _ => {}
                    }
                }
            }
            let quadros_janela = janela.len().max(1) as f64;
            let scroll_por_quadro = escritas_scroll as f64 / quadros_janela;
            let distintos: BTreeSet<u8> = scrolls.iter().cloned().collect();
            let scroll_atual = (scrolls.first().cloned().unwrap_or(0), scrolls.last().cloned().unwrap_or(0));
            let variou = scroll_anterior.map(|a| a != scroll_atual).unwrap_or(false);
            scroll_anterior = Some(scroll_atual);
            let classe_camera = if scroll_por_quadro > 2.5 {
                4 // split_raster: scroll reescrito várias vezes/quadro
            } else if scroll_por_quadro > 1.5 {
                1 // hud_window: segundo scroll (HUD) por quadro
            } else if distintos.len() > 4 || variou {
                0 // camera_segue: scroll muda entre janelas
            } else if scrolls.iter().any(|v| *v != 0) {
                2 // corte: scroll fixo não-zero
            } else {
                3 // tela_unica
            };
            camera.push(exemplo(
                [
                    (scroll_por_quadro / 4.0).min(1.0),
                    (distintos.len() as f64 / 32.0).min(1.0),
                    (mudancas_ctrl as f64 / 30.0).min(1.0),
                    (escritas_dados as f64 / 500.0).min(1.0),
                    (dma as f64 / 30.0).min(1.0),
                    if variou { 1.0 } else { 0.0 },
                    scroll_atual.0 as f64 / 255.0,
                    scroll_atual.1 as f64 / 255.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
                classe_camera,
            ));
            let canais = [pulsos > 0, triangulo > 0, ruido > 0, dmc > 0]
                .iter()
                .filter(|c| **c)
                .count();
            let classe_audio = if total_apu == 0 {
                5
            } else if canais >= 3 {
                4
            } else if pulsos >= triangulo && pulsos >= ruido && pulsos >= dmc {
                0
            } else if triangulo >= ruido && triangulo >= dmc {
                1
            } else if ruido >= dmc {
                2
            } else {
                3
            };
            audio.push(exemplo(
                [
                    fracao(pulsos, total_apu),
                    fracao(triangulo, total_apu),
                    fracao(ruido, total_apu),
                    fracao(dmc, total_apu),
                    (total_apu as f64 / 300.0).min(1.0),
                    canais as f64 / 4.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                ],
                classe_audio,
            ));
        }
        por_frente.insert("camera_hud", camera);
        por_frente.insert("audio", audio);
    }

    Ok(CorpusRom {
        nome: nome.to_string(),
        crc: perfil::crc_rom(rom),
        mapper: rom.cabecalho.mapper,
        quadros,
        instrucoes_executadas: trace.total_instrucoes,
        por_frente,
    })
}

fn corpus_sinteticas(quadros: u64) -> Vec<CorpusRom> {
    let roms: Vec<(&str, Vec<u8>)> = vec![
        ("sintetica-uxrom-m2", semantica::roms_sinteticas::rom_uxrom()),
        ("sintetica-cnrom-m3", semantica::roms_sinteticas::rom_cnrom()),
        ("sintetica-mmc1-m1", semantica::roms_sinteticas::rom_mmc1()),
        ("sintetica-enfase-m0", semantica::roms_sinteticas::rom_enfase()),
        ("sintetica-uxrom-hud-m2", semantica::roms_sinteticas::rom_uxrom_hud()),
        ("sintetica-cnrom-hud-m3", semantica::roms_sinteticas::rom_cnrom_hud()),
    ];
    roms.into_iter()
        .filter_map(|(nome, bytes)| {
            let rom = ines::analisar(&bytes).ok()?;
            extrair_corpus_trace(nome, &rom, quadros).ok()
        })
        .collect()
}

/// `rede trace <rom.nes>`: leave-one-ROM-out comparando treino
/// sintético (etapa 14) vs trace real vs misturado, no mesmo
/// held-out (a ROM inteira fora do treino).
pub fn comando_rede_trace(caminho: &str, quadros: u64) -> Result<String, String> {
    let bytes = fs::read(caminho).map_err(|e| format!("nao consegui ler {caminho}: {e}"))?;
    let rom = ines::analisar(&bytes).map_err(|e| format!("{caminho}: {e}"))?;
    let mut corpora = vec![extrair_corpus_trace(caminho, &rom, quadros)?];
    corpora.extend(corpus_sinteticas(quadros));
    let mut saida = String::new();
    saida.push_str(&format!(
        "rede trace: {} ROMs (1 do usuario + {} sinteticas mappers 0/1/2/3), {} quadros cada, leave-one-ROM-out\n",
        corpora.len(),
        corpora.len() - 1,
        quadros
    ));
    for corpus in &corpora {
        let total: usize = corpus.por_frente.values().map(|v| v.len()).sum();
        saida.push_str(&format!(
            "  corpus {}: mapper {} crc {:08X} instrucoes {} exemplos {}\n",
            corpus.nome, corpus.mapper, corpus.crc, corpus.instrucoes_executadas, total
        ));
    }
    for frente in Frente::ORIGINAIS {
        let (mut acertos_trace, mut acertos_sint, mut acertos_misto, mut total_held) =
            (0usize, 0usize, 0usize, 0usize);
        let mut linhas_rom = String::new();
        for (indice, held) in corpora.iter().enumerate() {
            let exemplos_held = held.por_frente.get(frente.nome()).cloned().unwrap_or_default();
            let treino_trace: Vec<Exemplo> = corpora
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != indice)
                .flat_map(|(_, c)| c.por_frente.get(frente.nome()).cloned().unwrap_or_default())
                .collect();
            if exemplos_held.len() < 20 || treino_trace.len() < 20 {
                linhas_rom.push_str(&format!(
                    "    {}: held-out {} insuficiente (declarado)\n",
                    held.nome,
                    exemplos_held.len()
                ));
                continue;
            }
            let sintetico = gerar_corpus(frente, 300, 0x6574_6170_6131_3500);
            let mut misto = treino_trace.clone();
            misto.extend(gerar_corpus(frente, 150, 0x6574_6170_6131_3500));
            let treinar = |corpus: &[Exemplo]| {
                ClassificadorFrente::treinar_com_divisao(
                    frente, corpus, 30, 0x6574_6170_6131_3501, true, |_| false,
                )
                .0
            };
            let p_trace = precisao_em(&treinar(&treino_trace), &exemplos_held);
            let p_sint = precisao_em(&treinar(&sintetico), &exemplos_held);
            let p_misto = precisao_em(&treinar(&misto), &exemplos_held);
            let regra = exemplos_held
                .iter()
                .filter(|e| classificar_por_regra(frente, &e.caracteristicas) == e.classe)
                .count() as f64
                / exemplos_held.len() as f64;
            acertos_trace += (p_trace * exemplos_held.len() as f64) as usize;
            acertos_sint += (p_sint * exemplos_held.len() as f64) as usize;
            acertos_misto += (p_misto * exemplos_held.len() as f64) as usize;
            total_held += exemplos_held.len();
            linhas_rom.push_str(&format!(
                "    {}: held-out {} trace {:.1}% sintetico {:.1}% misto {:.1}% (regra {:.1}%)\n",
                held.nome,
                exemplos_held.len(),
                p_trace * 100.0,
                p_sint * 100.0,
                p_misto * 100.0,
                regra * 100.0
            ));
        }
        if total_held > 0 {
            saida.push_str(&format!(
                "rede.{}: leave-one-ROM-out held-out {} precisao {:.1}% trace / {:.1}% sintetico / {:.1}% misto\n",
                frente.nome(),
                total_held,
                acertos_trace as f64 / total_held as f64 * 100.0,
                acertos_sint as f64 / total_held as f64 * 100.0,
                acertos_misto as f64 / total_held as f64 * 100.0,
            ));
        } else {
            saida.push_str(&format!(
                "rede.{}: sem held-out suficiente em nenhuma ROM (declarado)\n",
                frente.nome()
            ));
        }
        saida.push_str(&linhas_rom);
    }
    Ok(saida)
}

// ---------------------------------------------------------------------------
// Estado de treino por ROM + relato (companheiro do .perfil)
// ---------------------------------------------------------------------------

/// Caminho do estado: `--perfil jogo.perfil` => `jogo.perfil.rede`;
/// sem perfil, `<rom>.perfil.rede` ao lado da ROM.
pub fn caminho_estado(caminho_rom: &str, perfil: Option<&str>) -> PathBuf {
    match perfil {
        Some(perfil) if perfil.ends_with(".perfil") || Path::new(perfil).exists() => {
            PathBuf::from(format!("{perfil}.rede"))
        }
        _ => PathBuf::from(format!("{caminho_rom}.perfil.rede")),
    }
}

pub fn carregar_estado(
    caminho_rom: &str,
    perfil: Option<&str>,
    crc: u32,
) -> Result<perfil::EstadoTreinoRede, String> {
    let caminho = caminho_estado(caminho_rom, perfil);
    if !caminho.exists() {
        return Ok(perfil::EstadoTreinoRede::novo(crc));
    }
    let texto = fs::read_to_string(&caminho)
        .map_err(|e| format!("nao consegui ler {}: {e}", caminho.display()))?;
    let estado = perfil::EstadoTreinoRede::analisar_texto(&texto)
        .map_err(|e| format!("{}: {e}", caminho.display()))?;
    if estado.crc != crc {
        return Err(format!(
            "estado de rede {} e de outra ROM (crc {:08X}, esta ROM {:08X}); nao reaproveito",
            caminho.display(),
            estado.crc,
            crc
        ));
    }
    Ok(estado)
}

fn guardar_estado(
    caminho_rom: &str,
    perfil: Option<&str>,
    estado: &perfil::EstadoTreinoRede,
) -> Result<PathBuf, String> {
    let caminho = caminho_estado(caminho_rom, perfil);
    fs::write(&caminho, estado.exportar_texto())
        .map_err(|e| format!("nao consegui escrever {}: {e}", caminho.display()))?;
    Ok(caminho)
}

fn ler_rom_crc(caminho: &str) -> Result<(ines::Rom, u32), String> {
    let bytes = fs::read(caminho).map_err(|e| format!("nao consegui ler {caminho}: {e}"))?;
    let rom = ines::analisar(&bytes).map_err(|e| format!("{caminho}: {e}"))?;
    let crc = perfil::crc_rom(&rom);
    Ok((rom, crc))
}

/// Linha parseável de precisão por frente (contrato com a GUI).
fn linha_frente(estado: &perfil::EstadoTreinoRede, nome: &str) -> String {
    match estado.frente(nome) {
        Some(frente) if frente.exemplos > 0 => format!(
            "rede.{}: precisao {:.1}% (regra {:.1}%) confianca {:.1}% exemplos {} contraexemplos {} ligada={}{}",
            nome,
            frente.precisao * 100.0,
            frente.precisao_regra * 100.0,
            frente.confianca_media * 100.0,
            frente.exemplos,
            frente.contraexemplos,
            if frente.ligada { "sim" } else { "nao" },
            if frente.voltou_ao_deterministico {
                " voltou ao deterministico (fallback)"
            } else {
                ""
            },
        ),
        _ => format!("rede.{nome}: sem treino precisao 0.0% (regra 0.0%) ligada=nao"),
    }
}

/// `rede treinar`: autotreino incremental para esta ROM. Corpus de
/// trace dela (7 frentes originais, held-out por balde interno) +
/// corpus gerado das 6 novas; contraexemplos = erros no held-out +
/// relatos abertos da frente (prioridade). Precisão abaixo da regra
/// desliga a frente e declara a volta ao determinístico.
pub fn comando_rede_treinar(
    caminho: &str,
    perfil: Option<&str>,
    quadros: u64,
) -> Result<String, String> {
    let (rom, crc) = ler_rom_crc(caminho)?;
    let mut estado = carregar_estado(caminho, perfil, crc)?;
    let corpus = extrair_corpus_trace(caminho, &rom, quadros)?;
    estado.rodadas += 1;
    let mut saida = String::new();
    saida.push_str(&format!(
        "rede treinar: {} crc {:08X} rodada {} ({} quadros de trace, local)\n",
        caminho, crc, estado.rodadas, quadros
    ));
    for frente in Frente::TODAS {
        let (exemplos, relatorio, classificador) = if Frente::ORIGINAIS.contains(&frente) {
            let mut exemplos =
                corpus.por_frente.get(frente.nome()).cloned().unwrap_or_default();
            // Balde interno determinístico para held-out dentro da ROM.
            for (i, exemplo) in exemplos.iter_mut().enumerate() {
                exemplo.familia = (i % 25) as u32;
            }
            if exemplos.len() < 25 {
                saida.push_str(&format!(
                    "rede.{}: exemplos {} insuficientes nesta ROM; mantido estado anterior (declarado)\n",
                    frente.nome(),
                    exemplos.len()
                ));
                continue;
            }
            let (classificador, relatorio) = ClassificadorFrente::treinar_com_divisao(
                frente,
                &exemplos,
                40,
                0x6574_6170_6131_3501 ^ crc as u64,
                true,
                |e| e.familia % 5 == 4,
            );
            (exemplos, relatorio, classificador)
        } else {
            let exemplos = gerar_corpus(frente, 400, 0x6574_6170_6131_3500);
            let epocas = if frente == Frente::OpcodesIlegais { 150 } else { 40 };
            let (classificador, relatorio) = ClassificadorFrente::treinar_com_divisao(
                frente,
                &exemplos,
                epocas,
                0x6574_6170_6131_3501,
                frente == Frente::OpcodesIlegais,
                |e| e.familia % 5 == 4,
            );
            (exemplos, relatorio, classificador)
        };
        // Contraexemplos: erros no held-out + relatos abertos.
        let held_out: Vec<&Exemplo> =
            exemplos.iter().filter(|e| e.familia % 5 == 4).collect();
        let erros = held_out
            .iter()
            .filter(|e| classificador.classificar(&e.caracteristicas).0 != e.classe)
            .count();
        let confianca_media = if held_out.is_empty() {
            0.0
        } else {
            held_out
                .iter()
                .map(|e| classificador.classificar(&e.caracteristicas).1)
                .sum::<f64>()
                / held_out.len() as f64
        };
        let relatos_abertos = estado
            .problemas_conhecidos()
            .iter()
            .filter(|r| perfil::frente_do_relato(&r.categoria) == Some(frente.nome()))
            .count();
        let entrada = estado.frente_mut(frente.nome());
        entrada.precisao = relatorio.precisao_held_out;
        entrada.precisao_regra = relatorio.precisao_regra_held_out;
        entrada.confianca_media = confianca_media;
        entrada.exemplos += exemplos.len();
        entrada.contraexemplos += erros + relatos_abertos;
        entrada.pesos = classificador.serializar_pesos();
        if entrada.precisao >= entrada.precisao_regra {
            entrada.voltou_ao_deterministico = false;
        }
    }
    let revertidas = estado.aplicar_reversao();
    for frente in Frente::TODAS {
        saida.push_str(&linha_frente(&estado, frente.nome()));
        saida.push('\n');
        if revertidas.iter().any(|n| n == frente.nome()) {
            saida.push_str(&format!(
                "rede.{}: precisao caiu abaixo da regra deterministica; voltou ao deterministico (fallback)\n",
                frente.nome()
            ));
        }
    }
    let caminho_estado = guardar_estado(caminho, perfil, &estado)?;
    saida.push_str(&format!(
        "estado guardado em {} (rodada {}, reaproveitado na proxima conversao; treino 100% local)\n",
        caminho_estado.display(),
        estado.rodadas
    ));
    Ok(saida)
}

pub fn comando_rede_estado(caminho: &str, perfil: Option<&str>) -> Result<String, String> {
    let (_rom, crc) = ler_rom_crc(caminho)?;
    let estado = carregar_estado(caminho, perfil, crc)?;
    let mut saida = format!(
        "rede estado: {} crc {:08X} rodadas {} estado {}\n",
        caminho,
        crc,
        estado.rodadas,
        caminho_estado(caminho, perfil).display()
    );
    for nome in perfil::FRENTES_REDE {
        saida.push_str(&linha_frente(&estado, nome));
        saida.push('\n');
    }
    saida.push_str(&texto_problemas_conhecidos(&estado));
    Ok(saida)
}

/// Liga/desliga uma frente no estado (a GUI também pode usar
/// `--ajuste rede.<frente>=sim|nao` no construir).
pub fn comando_rede_frente(
    caminho: &str,
    perfil: Option<&str>,
    nome: &str,
    ligada: bool,
) -> Result<String, String> {
    if !perfil::FRENTES_REDE.contains(&nome) {
        return Err(format!(
            "frente de rede desconhecida: {nome} (use {})",
            perfil::FRENTES_REDE.join(", ")
        ));
    }
    let (_rom, crc) = ler_rom_crc(caminho)?;
    let mut estado = carregar_estado(caminho, perfil, crc)?;
    estado.frente_mut(nome).ligada = ligada;
    let revertidas = estado.aplicar_reversao();
    guardar_estado(caminho, perfil, &estado)?;
    let mut saida = format!("{}\n", linha_frente(&estado, nome));
    if revertidas.iter().any(|n| n == nome) {
        saida.push_str(&format!(
            "rede.{nome}: precisao caiu abaixo da regra deterministica; voltou ao deterministico (fallback)\n"
        ));
    }
    Ok(saida)
}

/// `rede exportar <rom> <saida.perfil>`: perfil resolvido + estado
/// companheiro `saida.perfil.rede` (treina antes se ainda não houver
/// estado, para o exportado já ir com precisão medida).
pub fn comando_rede_exportar(caminho: &str, saida_perfil: &str) -> Result<String, String> {
    let (rom, crc) = ler_rom_crc(caminho)?;
    let estado_local = caminho_estado(caminho, None);
    if !estado_local.exists() {
        comando_rede_treinar(caminho, None, 1800)?;
    }
    let estado = carregar_estado(caminho, None, crc)?;
    let resolvido = perfil::resolver_automatico(&rom);
    fs::write(saida_perfil, resolvido.exportar())
        .map_err(|e| format!("nao consegui escrever {saida_perfil}: {e}"))?;
    let companheiro = format!("{saida_perfil}.rede");
    fs::write(&companheiro, estado.exportar_texto())
        .map_err(|e| format!("nao consegui escrever {companheiro}: {e}"))?;
    Ok(format!(
        "rede exportar: perfil em {saida_perfil}, estado de treino em {companheiro} (crc {:08X}, {} rodadas, {} relatos)\n",
        crc,
        estado.rodadas,
        estado.relatos.len()
    ))
}

/// `rede importar <rom> <entrada.perfil>`: valida CRC/versão do
/// companheiro `entrada.perfil.rede` e guarda como estado local.
pub fn comando_rede_importar(caminho: &str, entrada_perfil: &str) -> Result<String, String> {
    let (_rom, crc) = ler_rom_crc(caminho)?;
    let companheiro = format!("{entrada_perfil}.rede");
    let texto = fs::read_to_string(&companheiro)
        .map_err(|e| format!("nao consegui ler {companheiro}: {e}"))?;
    let estado = perfil::EstadoTreinoRede::analisar_texto(&texto)
        .map_err(|e| format!("{companheiro}: {e}"))?;
    if estado.crc != crc {
        return Err(format!(
            "estado importado e de outra ROM (crc {:08X}, esta ROM {:08X}); importacao recusada",
            estado.crc, crc
        ));
    }
    let destino = guardar_estado(caminho, None, &estado)?;
    let mut saida = format!(
        "rede importar: estado de {companheiro} guardado em {} ({} rodadas)\n",
        destino.display(),
        estado.rodadas
    );
    for nome in perfil::FRENTES_REDE {
        saida.push_str(&linha_frente(&estado, nome));
        saida.push('\n');
    }
    Ok(saida)
}

// ---------------------------------------------------------------------------
// Relato de problema
// ---------------------------------------------------------------------------

/// Problemas conhecidos para o relatório da conversão seguinte.
pub fn texto_problemas_conhecidos(estado: &perfil::EstadoTreinoRede) -> String {
    let problemas = estado.problemas_conhecidos();
    if problemas.is_empty() {
        return String::new();
    }
    let mut texto = format!("problemas conhecidos nesta ROM ({}):\n", problemas.len());
    for relato in problemas {
        texto.push_str(&format!(
            "  problema.{}: estado={} id={} cena={} descricao={}{}\n",
            relato.categoria,
            estado_relato_saida(&relato.estado),
            relato.id,
            relato.cena,
            relato.descricao,
            if relato.anexo.is_empty() {
                String::new()
            } else {
                format!(" anexo={}", relato.anexo)
            },
        ));
    }
    texto
}

fn estado_relato_saida(estado: &str) -> &str {
    match estado {
        "corrigido_na_conversao" => "corrigido",
        outro => outro,
    }
}

/// `relato registrar`: persiste no estado da ROM (CRC), copia o
/// anexo para `<estado>.anexos/` quando o arquivo existe, e entra
/// como prioridade/contraexemplo da frente correspondente.
pub fn comando_relato_registrar(
    caminho: &str,
    perfil: Option<&str>,
    categoria: &str,
    descricao: &str,
    momento: &str,
    anexo: Option<&str>,
) -> Result<String, String> {
    let (_rom, crc) = ler_rom_crc(caminho)?;
    let mut estado = carregar_estado(caminho, perfil, crc)?;
    let id = estado.adicionar_relato(categoria, descricao, momento, "")?;
    let mut nota_anexo = String::new();
    if let Some(anexo) = anexo {
        let nome_arquivo = Path::new(anexo)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| anexo.to_string());
        if Path::new(anexo).exists() {
            let pasta = PathBuf::from(format!(
                "{}.anexos",
                caminho_estado(caminho, perfil).display()
            ));
            fs::create_dir_all(&pasta)
                .map_err(|e| format!("nao consegui criar {}: {e}", pasta.display()))?;
            let destino = pasta.join(format!("{id}-{nome_arquivo}"));
            fs::copy(anexo, &destino)
                .map_err(|e| format!("nao consegui copiar anexo {anexo}: {e}"))?;
            nota_anexo = format!(" anexo copiado para {}", destino.display());
        } else {
            nota_anexo = format!(" anexo {anexo} nao encontrado; guardada so a referencia");
        }
        if let Some(relato) = estado.relatos.iter_mut().find(|r| r.id == id) {
            relato.anexo = nome_arquivo;
        }
    }
    guardar_estado(caminho, perfil, &estado)?;
    Ok(format!(
        "problema.{categoria}: estado=relatado id={id} cena={momento} descricao={descricao}{nota_anexo}\nrelato guardado no perfil da ROM (crc {:08X}); entra como contraexemplo/prioridade{}\n",
        crc,
        match perfil::frente_do_relato(categoria) {
            Some(frente) => format!(" da frente rede.{frente}"),
            None => " da apresentacao (fora das 13 frentes)".to_string(),
        }
    ))
}

pub fn comando_relato_listar(caminho: &str, perfil: Option<&str>) -> Result<String, String> {
    let (_rom, crc) = ler_rom_crc(caminho)?;
    let estado = carregar_estado(caminho, perfil, crc)?;
    if estado.relatos.is_empty() {
        return Ok(format!("relato listar: nenhum problema relatado nesta ROM (crc {crc:08X})\n"));
    }
    let mut saida = String::new();
    for relato in &estado.relatos {
        saida.push_str(&format!(
            "problema.{}: estado={} id={} cena={} descricao={}{}\n",
            relato.categoria,
            estado_relato_saida(&relato.estado),
            relato.id,
            relato.cena,
            relato.descricao,
            if relato.anexo.is_empty() {
                String::new()
            } else {
                format!(" anexo={}", relato.anexo)
            },
        ));
    }
    Ok(saida)
}

pub fn comando_relato_estado(
    caminho: &str,
    perfil: Option<&str>,
    id: u64,
    novo_estado: &str,
) -> Result<String, String> {
    // A GUI usa "corrigido"; o estado interno é corrigido_na_conversao.
    let interno = if novo_estado == "corrigido" {
        "corrigido_na_conversao"
    } else {
        novo_estado
    };
    let (_rom, crc) = ler_rom_crc(caminho)?;
    let mut estado = carregar_estado(caminho, perfil, crc)?;
    estado.definir_estado_relato(id, interno)?;
    guardar_estado(caminho, perfil, &estado)?;
    comando_relato_listar(caminho, perfil)
}

/// Texto de problemas conhecidos para anexar ao relatório de
/// conversão (vazio se não houver estado/relatos).
pub fn problemas_conhecidos_da_rom(caminho: &str, perfil: Option<&str>) -> String {
    let Ok((_rom, crc)) = ler_rom_crc(caminho) else {
        return String::new();
    };
    match carregar_estado(caminho, perfil, crc) {
        Ok(estado) => texto_problemas_conhecidos(&estado),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_teste(nome: &str) -> PathBuf {
        let pasta = std::env::temp_dir().join(format!("nes2gbc-rede-{nome}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&pasta);
        fs::create_dir_all(&pasta).unwrap();
        pasta
    }

    #[test]
    fn corpus_trace_sintetica_tem_exemplos() {
        let bytes = semantica::roms_sinteticas::rom_uxrom();
        let rom = ines::analisar(&bytes).unwrap();
        let corpus = extrair_corpus_trace("uxrom", &rom, 600).unwrap();
        assert!(corpus.por_frente["codigo_dado"].len() > 100);
        assert!(!corpus.por_frente["flags"].is_empty());
        assert!(!corpus.por_frente["camera_hud"].is_empty());
        assert!(!corpus.por_frente["audio"].is_empty());
    }

    #[test]
    fn treinar_guardar_recarregar_exportar_importar_e_relato() {
        let pasta = pasta_teste("ponta-a-ponta");
        let rom_caminho = pasta.join("jogo.nes");
        fs::write(&rom_caminho, semantica::roms_sinteticas::rom_cnrom()).unwrap();
        let rom_str = rom_caminho.to_str().unwrap();

        // Relato antes do treino: vira prioridade e sobrevive.
        let saida = comando_relato_registrar(
            rom_str, None, "som", "som falhando na fase", "fase 1", None,
        )
        .unwrap();
        assert!(saida.contains("problema.som: estado=relatado"), "{saida}");

        let treino = comando_rede_treinar(rom_str, None, 600).unwrap();
        assert!(treino.contains("rede.codigo_dado:"), "{treino}");
        assert!(treino.contains("precisao"), "{treino}");
        assert!(treino.contains("(regra"), "{treino}");

        // Recarregar: estado mostra precisão e o problema conhecido.
        let estado = comando_rede_estado(rom_str, None).unwrap();
        assert!(estado.contains("rodadas 1"), "{estado}");
        assert!(estado.contains("problema.som: estado=relatado"), "{estado}");
        let listar = comando_relato_listar(rom_str, None).unwrap();
        assert!(listar.contains("problema.som: estado=relatado"), "{listar}");

        // Incremental: segunda rodada reaproveita.
        let treino2 = comando_rede_treinar(rom_str, None, 600).unwrap();
        assert!(treino2.contains("rodada 2"), "{treino2}");

        // Exportar/importar junto do .perfil.
        let perfil_saida = pasta.join("jogo.perfil");
        comando_rede_exportar(rom_str, perfil_saida.to_str().unwrap()).unwrap();
        assert!(perfil_saida.exists());
        assert!(Path::new(&format!("{}.rede", perfil_saida.display())).exists());
        fs::remove_file(caminho_estado(rom_str, None)).unwrap();
        let importado =
            comando_rede_importar(rom_str, perfil_saida.to_str().unwrap()).unwrap();
        assert!(importado.contains("rede.codigo_dado:"), "{importado}");
        let listar2 = comando_relato_listar(rom_str, None).unwrap();
        assert!(listar2.contains("problema.som"), "{listar2}");

        // Estado do relato muda e some dos problemas conhecidos ao confirmar.
        comando_relato_estado(rom_str, None, 1, "corrigido").unwrap();
        let listar3 = comando_relato_listar(rom_str, None).unwrap();
        assert!(listar3.contains("estado=corrigido"), "{listar3}");
        comando_relato_estado(rom_str, None, 1, "confirmado").unwrap();
        assert!(problemas_conhecidos_da_rom(rom_str, None).is_empty());
        let _ = fs::remove_dir_all(&pasta);
    }
}
