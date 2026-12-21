// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Benchmark honesto: rede vs. heurísticas num conjunto sintético com
//! função de ganho conhecida, fator oculto e ruído determinístico,
//! média de 5 pares treino/teste com sementes distintas. Rodar com:
//! `cargo run --release --manifest-path crates/rede_neural/Cargo.toml --example benchmark`

use rede_neural::*;
use std::time::Instant;

fn main() {
    let pares = [(1001u64, 2002u64), (3003, 4004), (5005, 6006), (7007, 8008), (9009, 1010)];
    let ks = [10usize, 20, 50];
    let mut soma = [[0.0f64; 3]; 3]; // [k][rede, custo, custo*freq]
    let mut tempo_treino_total = std::time::Duration::ZERO;
    let mut tempo_inferencia_total = std::time::Duration::ZERO;

    for (semente_treino, semente_teste) in pares {
        let treino = gerar_conjunto_sintetico(2000, semente_treino);
        let teste = gerar_conjunto_sintetico(500, semente_teste);
        let lista: Vec<Candidato> = teste.iter().map(|e| e.candidato).collect();

        let inicio = Instant::now();
        let (rede, relatorio) = RedeNeural::treinar(&treino, &ConfigTreino::default()).unwrap();
        tempo_treino_total += inicio.elapsed();

        let repeticoes = 20;
        let inicio = Instant::now();
        let mut propostas = Vec::new();
        for _ in 0..repeticoes {
            propostas = rede.propor_ordenado(&lista);
        }
        tempo_inferencia_total += inicio.elapsed() / repeticoes;

        let ids_rede: Vec<u64> = propostas.iter().map(|p| p.candidato().id).collect();
        let ids_custo: Vec<u64> =
            ordenar_por_custo_estimado(&lista).iter().map(|c| c.id).collect();
        let ids_custo_freq: Vec<u64> = ordenar_por_custo_vezes_frequencia(&lista)
            .iter()
            .map(|c| c.id)
            .collect();
        print!(
            "sementes {semente_treino}/{semente_teste}: EQM {:.0} -> {:.0} |",
            relatorio.eqm_inicial, relatorio.eqm_final
        );
        for (indice_k, &k) in ks.iter().enumerate() {
            let valores = [
                precisao_top_k(&ids_rede, &teste, k),
                precisao_top_k(&ids_custo, &teste, k),
                precisao_top_k(&ids_custo_freq, &teste, k),
            ];
            for (metodo, valor) in valores.iter().enumerate() {
                soma[indice_k][metodo] += valor;
            }
            print!(" top-{k}: rede={:.4} custo={:.4} custo*freq={:.4} |", valores[0], valores[1], valores[2]);
        }
        println!();
    }

    let n = pares.len() as f64;
    println!(
        "média de {} pares: treino {:?}/vez (2000 exemplos, {} épocas), inferência {:?} para ordenar 500 ({:.2} µs/candidato)",
        pares.len(),
        tempo_treino_total / pares.len() as u32,
        ConfigTreino::default().epocas,
        tempo_inferencia_total / pares.len() as u32,
        (tempo_inferencia_total / pares.len() as u32).as_secs_f64() * 1e6 / 500.0,
    );
    for (indice_k, &k) in ks.iter().enumerate() {
        println!(
            "precisão média top-{k} (ganho/oráculo): rede={:.4} custo={:.4} custo*freq={:.4}",
            soma[indice_k][0] / n,
            soma[indice_k][1] / n,
            soma[indice_k][2] / n,
        );
    }
}
