// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Análise de paleta do oráculo (etapa 13): paletas distintas e
//! valores da máscara $2001 ao longo do roteiro determinístico, para
//! separar erro de conversão de cor de efeito do LCD do GBC.
//!
//! Uso: cargo run --release -p semantica --example analisar_paleta --
//!      <rom.nes> [quadros]

use std::collections::{BTreeMap, BTreeSet};

use semantica::apresentacao::{coletar_amostras, EventoApresentacao};

fn main() {
    let argumentos: Vec<String> = std::env::args().collect();
    let caminho = argumentos.get(1).expect("uso: analisar_paleta <rom.nes> [quadros]");
    let quadros: u64 = argumentos.get(2).and_then(|t| t.parse().ok()).unwrap_or(3600);
    let dados = std::fs::read(caminho).expect("ler ROM");
    let rom = ines::analisar(&dados).expect("ROM valida");
    let resolvido = perfil::resolver_automatico(&rom);
    let amostras = coletar_amostras(&rom, &resolvido, quadros).expect("coletar amostras");

    // Todas as escritas em $2001 (registrador 1) do roteiro: e onde
    // moram cinza (bit 0) e enfase de cor (bits 5-7).
    let mut mascaras: BTreeMap<u8, u64> = BTreeMap::new();
    for amostra in &amostras {
        for evento in &amostra.eventos {
            if let EventoApresentacao::EscritaPpu { registrador: 1, valor, .. } = evento {
                *mascaras.entry(*valor).or_default() += 1;
            }
        }
    }
    println!("escritas em $2001 (valor: quantidade):");
    for (valor, quantidade) in &mascaras {
        println!(
            "  ${valor:02x} x{quantidade} (cinza={} enfase={:03b} bg={} sprites={})",
            valor & 1,
            valor >> 5,
            (valor >> 3) & 1,
            (valor >> 4) & 1
        );
    }

    // Paletas distintas com o primeiro quadro em que aparecem e por
    // quantos quadros persistem; cenas nomeadas pelo quadro do roteiro
    // (titulo ~60, mapa apos o Start, partida depois).
    let mut paletas: BTreeMap<[u8; 32], (u64, u64)> = BTreeMap::new();
    let mut indices_usados: BTreeSet<u8> = BTreeSet::new();
    for amostra in &amostras {
        if !amostra.renderizou {
            continue;
        }
        let entrada = paletas.entry(amostra.paleta).or_insert((amostra.numero, 0));
        entrada.1 += 1;
        for cor in amostra.paleta {
            indices_usados.insert(cor & 0x3f);
        }
    }
    println!("paletas distintas renderizadas: {}", paletas.len());
    for (paleta, (primeiro, total)) in &paletas {
        let bg: Vec<String> = paleta[..16].iter().map(|c| format!("{:02x}", c & 0x3f)).collect();
        let obj: Vec<String> = paleta[16..].iter().map(|c| format!("{:02x}", c & 0x3f)).collect();
        println!(
            "  quadros {primeiro}.. (+{total}) BG[{}] OBJ[{}]",
            bg.join(" "),
            obj.join(" ")
        );
    }
    let indices: Vec<String> = indices_usados.iter().map(|c| format!("{c:02x}")).collect();
    println!("indices NES usados: {}", indices.join(" "));
    for quadro in [60u64, 300, 600, 1200, 2400] {
        if let Some(amostra) = amostras.get(quadro as usize) {
            let bg: Vec<String> = amostra.paleta[..16].iter().map(|c| format!("{:02x}", c & 0x3f)).collect();
            let obj: Vec<String> = amostra.paleta[16..].iter().map(|c| format!("{:02x}", c & 0x3f)).collect();
            println!(
                "quadro {quadro}: mascara=${:02x} BG[{}] OBJ[{}]",
                amostra.mascara,
                bg.join(" "),
                obj.join(" ")
            );
        }
    }
}
