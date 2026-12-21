// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Sonda da etapa 10: título 360 de lógica, Start 10, depois conta
// lógica/VBlank e histograma de PC para localizar travamento.

use std::collections::BTreeMap;

fn avancar(sim: &mut sm83::Simulador, alvo: u32) -> u64 {
    let mut contados = 0u32;
    let mut anterior = sim.ler(0xc81a);
    let mut passos = 0u64;
    while contados < alvo && passos < 200_000_000 {
        sim.passo().expect("simulador parou");
        passos += 1;
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            contados += atual.wrapping_sub(anterior) as u32;
            anterior = atual;
        }
    }
    println!("avancar {alvo}: contados={contados} passos={passos} ciclos={}", sim.ciclos);
    passos
}

fn main() {
    let caminho = std::env::args().nth(1).expect("uso: sonda_partida <rom.nes|rom.gbc>");
    let bytes = std::fs::read(&caminho).unwrap();
    let rom_gbc = if caminho.ends_with(".nes") {
        let rom = ines::analisar(&bytes).unwrap();
        let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
        oraculo.executar_quadros(1800, semantica::roteiro_botoes);
        let trace = oraculo.trace().clone();
        let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();
        let resolvido = perfil::resolver_automatico(&rom);
        gerar::gerar_semantico_com_perfil(&rom, &programa, Some((&trace, 1800)), &resolvido)
            .unwrap()
            .rom_gbc
    } else {
        bytes
    };
    let mut sim = sm83::Simulador::novo(rom_gbc);
    avancar(&mut sim, 360);
    sim.definir_joypad(0x08);
    avancar(&mut sim, 10);
    sim.definir_joypad(0);
    println!(
        "apos Start: logica_lo={} vblank={} pc={:#06x} banco={}",
        sim.ler(0xc81a),
        sim.ler(0xcb21),
        sim.pc,
        sim.banco_rom_atual()
    );
    let mut hist: BTreeMap<(u16, u16), u64> = BTreeMap::new();
    let mut anterior = sim.ler(0xc81a);
    let mut contados = 0u32;
    for _ in 0..20_000_000u64 {
        *hist.entry((sim.banco_rom_atual(), sim.pc)).or_default() += 1;
        sim.passo().expect("simulador parou");
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            contados += atual.wrapping_sub(anterior) as u32;
            anterior = atual;
        }
    }
    println!(
        "20M passos: logica+={contados} logica_lo={} vblank={} ciclos={} pc={:#06x} banco={}",
        sim.ler(0xc81a),
        sim.ler(0xcb21),
        sim.ciclos,
        sim.pc,
        sim.banco_rom_atual()
    );
    let mut itens: Vec<_> = hist.into_iter().collect();
    itens.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for ((banco, pc), n) in itens.into_iter().take(20) {
        println!("banco {banco} pc ${pc:04X}: {n}");
    }
}
