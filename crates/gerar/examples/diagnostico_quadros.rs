// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnóstico por quadro de lógica (etapa 10): atribui os ciclos T
// de cada quadro da carga fixa (600 quadros desde o Start) às
// rotinas do runtime e ao código rebaixado, e imprime os quadros
// mais caros com a quebra — é onde a distribuição mora.
//
// Uso: diagnostico_quadros <rom.nes>

use std::collections::BTreeMap;

fn avancar_logica(sim: &mut sm83::Simulador, alvo: u32) {
    let mut contados = 0u32;
    let mut anterior = sim.ler(0xc81a);
    while contados < alvo {
        sim.passo().expect("simulador SM83 parou");
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            contados += atual.wrapping_sub(anterior) as u32;
            anterior = atual;
        }
    }
}

fn main() {
    let caminho = std::env::args().nth(1).expect("uso: diagnostico_quadros <rom.nes>");
    let bytes = std::fs::read(&caminho).unwrap();
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();
    let resultado = gerar::gerar_semantico(&rom, &programa, Some((&trace, 1800))).unwrap();
    let mapa = resultado.mapa_codigo.clone();
    let mut rotulos: Vec<(u16, String)> = resultado
        .rotulos_runtime
        .iter()
        .map(|(n, e)| (*e, n.clone()))
        .collect();
    rotulos.sort();
    rotulos.dedup_by(|a, b| a.0 == b.0);
    let (banco_espera, endereco_espera) = mapa
        .iter()
        .find(|(_, _, nes)| *nes == 0xf291)
        .map(|(b, e, _)| (*b, *e))
        .unwrap();

    let mut sim = sm83::Simulador::novo(resultado.rom_gbc.clone());
    avancar_logica(&mut sim, 360);
    sim.definir_joypad(0x08);
    avancar_logica(&mut sim, 10);
    sim.definir_joypad(0);

    // (quadro, total, espera, quebra por rotina)
    let mut quadros: Vec<(u32, u64, u64, BTreeMap<String, u64>)> = Vec::new();
    let mut contados = 0u32;
    let mut anterior = sim.ler(0xc81a);
    let mut quebra: BTreeMap<String, u64> = BTreeMap::new();
    let mut quebra_no: BTreeMap<u16, u64> = BTreeMap::new();
    let mut quadros_no: Vec<(u32, BTreeMap<u16, u64>)> = Vec::new();
    let mut entradas_no: BTreeMap<u16, u64> = BTreeMap::new();
    let mut total_quadro = 0u64;
    let mut espera_quadro = 0u64;
    while contados < 600 {
        let pc = sim.pc;
        let na_espera = pc >= endereco_espera
            && pc < endereco_espera + 64
            && sim.banco_rom_atual() as u8 == banco_espera
            && {
                let i = mapa.partition_point(|(b, e, _)| (*b, *e) <= (banco_espera, pc));
                i > 0 && mapa[i - 1].2 == 0xf291
            };
        let ciclos = sim.passo().expect("simulador SM83 parou") as u64;
        total_quadro += ciclos;
        if na_espera {
            espera_quadro += ciclos;
        }
        let nome = if pc < 0x4000 {
            match rotulos.binary_search_by_key(&pc, |(e, _)| *e) {
                Ok(i) => rotulos[i].1.clone(),
                Err(0) => "cabecalho/boot".to_string(),
                Err(i) => rotulos[i - 1].1.clone(),
            }
        } else if pc < 0x8000 {
            "codigo_rebaixado".to_string()
        } else {
            "fora_rom".to_string()
        };
        *quebra.entry(nome).or_default() += ciclos;
        if pc >= 0x4000 && pc < 0x8000 {
            let banco = sim.banco_rom_atual() as u8;
            let i = mapa.partition_point(|(b, e, _)| (*b, *e) <= (banco, pc));
            if i > 0 && mapa[i - 1].0 == banco {
                *quebra_no.entry(mapa[i - 1].2).or_default() += ciclos;
            }
        }
        if pc >= 0x4000 && pc < 0x8000 {
            let banco = sim.banco_rom_atual() as u8;
            if let Ok(i) = mapa.binary_search(&(banco, pc, 0)) {
                let _ = i;
            }
            // entrada de no: pc casa exatamente um endereco do mapa
            let i = mapa.partition_point(|(b, e, _)| (*b, *e) < (banco, pc));
            if i < mapa.len() && mapa[i].0 == banco && mapa[i].1 == pc {
                *entradas_no.entry(mapa[i].2).or_default() += 1;
            }
        }

        let atual = sim.ler(0xc81a);
        if atual != anterior {
            contados += atual.wrapping_sub(anterior) as u32;
            anterior = atual;
            quadros.push((contados, total_quadro, espera_quadro, std::mem::take(&mut quebra)));
            quadros_no.push((contados, std::mem::take(&mut quebra_no)));
            total_quadro = 0;
            espera_quadro = 0;
        }
    }

    // Histograma do trabalho (total - espera) por quadro.
    let mut trabalhos: Vec<u64> = quadros.iter().map(|q| q.1 - q.2).collect();
    trabalhos.sort_unstable();
    let n = trabalhos.len();
    println!(
        "trabalho/quadro T: min {} p25 {} mediana {} p75 {} p90 {} p95 {} p99 {} max {}",
        trabalhos[0],
        trabalhos[n / 4],
        trabalhos[n / 2],
        trabalhos[3 * n / 4],
        trabalhos[9 * n / 10],
        trabalhos[19 * n / 20],
        trabalhos[99 * n / 100],
        trabalhos[n - 1]
    );
    let faixas = [70_000u64, 100_000, 120_000, 139_600, 170_000, 280_000, 560_000];
    let mut anterior_faixa = 0u64;
    for faixa in faixas {
        let c = trabalhos.iter().filter(|&&t| t > anterior_faixa && t <= faixa).count();
        println!("trabalho ({anterior_faixa}, {faixa}] T: {c} quadros");
        anterior_faixa = faixa;
    }
    println!(
        "trabalho > 560000 T: {} quadros",
        trabalhos.iter().filter(|&&t| t > 560_000).count()
    );

    if let Some(alvos) = std::env::args().nth(2) {
        if alvos != "sequencia" {
            for alvo in alvos.split(',').filter_map(|t| t.parse::<u32>().ok()) {
                if let Some((quadro, total, espera, quebra)) =
                    quadros.iter().find(|q| q.0 == alvo)
                {
                    let mut itens: Vec<(&String, &u64)> = quebra.iter().collect();
                    itens.sort_by_key(|(_, c)| std::cmp::Reverse(**c));
                    println!("quadro {quadro}: total {total} espera {espera}");
                    for (nome, c) in itens.iter().take(20) {
                        println!("  {c:>8} {nome}");
                    }
                    if let Some((_, nos)) = quadros_no.iter().find(|q| q.0 == alvo) {
                        let mut itens_no: Vec<(&u16, &u64)> = nos.iter().collect();
                        itens_no.sort_by_key(|(_, c)| std::cmp::Reverse(**c));
                        for (endereco, c) in itens_no.iter().take(20) {
                            println!("  no ${endereco:04X}: {c}");
                        }
                    }
                }
            }
            return;
        }
    }
    if std::env::args().nth(2).as_deref() == Some("sequencia") {
        for (quadro, total, espera, _) in &quadros {
            println!("q{quadro} trabalho={} espera={espera}", total - espera);
        }
        return;
    }

    // Agregado etapa 11: rotinas e nos no total e nos quadros caros.
    for (rotulo, filtro) in [("total", 0u64), ("caros>139600", 139_600u64), ("partida455+", 0u64)] {
        let mut agg: BTreeMap<String,u64> = BTreeMap::new();
        let mut aggn: BTreeMap<u16,u64> = BTreeMap::new();
        let mut soma=0u64; let mut nq=0;
        for (q,total,espera,quebra) in &quadros {
            if total-espera <= filtro { continue; }
            if rotulo == "partida455+" && *q < 455 { continue; }
            nq+=1; soma+=total-espera;
            for (nome,c) in quebra { *agg.entry(nome.clone()).or_default()+=c; }
            if let Some((_,nos)) = quadros_no.iter().find(|x| x.0==*q) {
                for (e,c) in nos { *aggn.entry(*e).or_default()+=c; }
            }
        }
        println!("== agregado {rotulo}: {nq} quadros, trabalho {soma} T, media {}/quadro", if nq>0 {soma/nq as u64} else {0});
        let mut itens: Vec<_> = agg.iter().collect();
        itens.sort_by_key(|(_,c)| std::cmp::Reverse(**c));
        for (nome,c) in itens.iter().take(60) { println!("  {c:>10} {:5.1}% {nome}", **c as f64*100.0/soma as f64); }
        let mut itensn: Vec<_> = aggn.iter().collect();
        itensn.sort_by_key(|(_,c)| std::cmp::Reverse(**c));
        for (e,c) in itensn.iter().take(25) { println!("  no ${e:04X}: {c}"); }
    }

    {
        let mut itens: Vec<_> = entradas_no.iter().collect();
        itens.sort_by_key(|(_, c)| std::cmp::Reverse(**c));
        println!("== entradas por no (600 quadros):");
        for (e, c) in itens.iter().take(30) { println!("  ${e:04X}: {c} entradas ({:.1}/quadro)", **c as f64/600.0); }
        let total_entradas: u64 = entradas_no.values().sum();
        println!("  total entradas nos: {total_entradas} ({:.0}/quadro)", total_entradas as f64/600.0);
    }
    quadros.sort_by_key(|q| std::cmp::Reverse(q.1 - q.2));
    for (quadro, total, espera, quebra) in quadros.iter().take(12) {
        let mut itens: Vec<(&String, &u64)> = quebra.iter().collect();
        itens.sort_by_key(|(_, c)| std::cmp::Reverse(**c));
        let resumo: Vec<String> = itens
            .iter()
            .take(8)
            .map(|(nome, c)| format!("{nome}={c}"))
            .collect();
        println!(
            "quadro {quadro}: total {total} T, espera {espera} T, trabalho {} T | {}",
            total - espera,
            resumo.join(" ")
        );
    }
}
