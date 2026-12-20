// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnostico local: vigia um byte da sombra NT (banco WRAM 2).
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(30_000_000);
    let alvo = u16::from_str_radix(&std::env::args().nth(3).unwrap_or_else(|| "d144".into()), 16).unwrap();
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let mut anterior = sim.ler_wram_banco(2, alvo);
    for i in 0..passos {
        if let Err(e) = sim.passo() { println!("erro {i}: {e}"); break; }
        let agora = sim.ler_wram_banco(2, alvo);
        if agora != anterior {
            println!("passo {i} ${alvo:04X}: {anterior:02X}->{agora:02X} pc_gbc={:04X} pc_nes=${:02X}{:02X} zp00={:02X} zp01={:02X} zp02={:02X} zp7f={:02X} quadro={}",
                sim.pc, sim.ler(0xcb41), sim.ler(0xcb40), sim.ler(0xc000), sim.ler(0xc001), sim.ler(0xc002), sim.ler(0xc07f),
                sim.ler(0xc81a) as u16 | ((sim.ler(0xc81b) as u16) << 8));
            println!("  S={:02X} pilha: {}", sim.ler(0xff85), (0x1e0..0x200u16).map(|j| format!("{:02X}", sim.ler(0xc000 + j))).collect::<Vec<_>>().join(" "));
            println!("  historico: {}", (0..16u16).map(|j| format!("${:02X}{:02X}", sim.ler(0xcb31 + j * 2), sim.ler(0xcb30 + j * 2))).collect::<Vec<_>>().join(" "));
            anterior = agora;
        }
    }
}
