// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Depuração do lote de VRAM (etapa 10): roda o simulador por N
// passos e imprime os PCs mais frequentes e o contador de lógica.
//
// Uso: depurar_lote <rom.nes> [passos]

use std::collections::BTreeMap;

fn main() {
    let caminho = std::env::args().nth(1).expect("uso: depurar_lote <rom.nes> [passos]");
    let passos: u64 = std::env::args()
        .nth(2)
        .and_then(|t| t.parse().ok())
        .unwrap_or(5_000_000);
    let bytes = std::fs::read(&caminho).unwrap();
    if caminho.ends_with(".GBC") || caminho.ends_with(".gbc") {
        let mut sim = sm83::Simulador::novo(bytes);
        for _ in 0..passos {
            if sim.passo().is_err() { break; }
        }
        println!("ROM pronta: ciclos={} logica_lo={} vblank_total={} pc={:#06x}",
            sim.ciclos, sim.ler(0xc81a), sim.ler(0xcb21), sim.pc);
        return;
    }
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();
    let resultado = gerar::gerar_semantico(&rom, &programa, Some((&trace, 1800))).unwrap();
    for nome in ["preencher_vram", "copiar_vram_ram", "lote_vram", "lote_pedaco", "lote_individual"] {
        println!("{nome} = {:?}", resultado.rotulos_runtime.get(nome));
    }
    let mut rotulos: Vec<(u16, String)> = resultado
        .rotulos_runtime
        .iter()
        .map(|(n, e)| (*e, n.clone()))
        .collect();
    rotulos.sort();
    for (endereco, nome) in rotulos.iter().filter(|(e, _)| (0x0f00..0x1200).contains(e)) {
        println!("rotulo ${endereco:04X} {nome}");
    }
    let mut sim = sm83::Simulador::novo(resultado.rom_gbc.clone());
    let mut pcs: BTreeMap<(u8, u16), u64> = BTreeMap::new();
    let mut entradas: BTreeMap<u16, u64> = BTreeMap::new();
    for _ in 0..passos {
        if [0x105e, 0x1068].contains(&sim.pc) {
            *entradas.entry(sim.pc).or_default() += 1;
        }
        *pcs.entry((sim.banco_rom_atual() as u8, sim.pc)).or_default() += 1;
        if sim.passo().is_err() {
            println!("simulador parou em pc={:#06x}", sim.pc);
            break;
        }
    }
    println!("entradas lote: {entradas:?}");
    println!(
        "ciclos={} logica_lo={} vblank_total={} pc={:#06x} banco={}",
        sim.ciclos,
        sim.ler(0xc81a),
        sim.ler(0xcb21),
        sim.pc,
        sim.banco_rom_atual()
    );
    let mut ordenado: Vec<((u8, u16), u64)> = pcs.into_iter().collect();
    ordenado.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
    for ((banco, pc), c) in ordenado.iter().take(15) {
        println!("banco {banco} pc ${pc:04X}: {c}");
    }
}
