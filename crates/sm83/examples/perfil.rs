// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnostico local: amostra PC por faixa de endereco.
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(60_000_000);
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let mut faixas = [0u64; 32];
    for i in 0..passos {
        if i == 30_000_000 { sim.definir_joypad(0x08); }
        if i == 33_000_000 { sim.definir_joypad(0); }
        if i > 40_000_000 {
            if sim.pc < 0x2000 { faixas[(sim.pc >> 8) as usize] += 1; }
        }
        sim.passo().unwrap();
    }
    for (i, n) in faixas.iter().enumerate() {
        if *n > 0 { println!("{:04X}-{:04X}: {}", i << 8, (i << 8) + 0xff, n); }
    }
    println!("quadro={}", sim.ler(0xc81a) as u16 | (sim.ler(0xc81b) as u16) << 8);
}
