// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnostico local: traca PCs ate um limite.
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom); let mut anterior = 0u16;
    for i in 0..passos {
        if sim.pc >= 0x02b5 && sim.pc < 0x0400 {
            println!("{i} pc={:04X} a={:02X} b={:02X} c={:02X} d={:02X} e={:02X} h={:02X} l={:02X} sp={:04X}",
                sim.pc, sim.a, sim.b, sim.c, sim.d, sim.e, sim.h, sim.l, sim.sp);
        }
        if let Err(e) = sim.passo() { println!("erro {i}: {e} pc={:04X}", sim.pc); break; }
    }
}
