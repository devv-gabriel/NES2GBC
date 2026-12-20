// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnostico local: vigia SCX/SCY e rolagem do NES.
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(450_000_000);
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let (mut scx, mut scy) = (0u8, 0u8);
    for i in 0..passos {
        if i == 130_000_000 { sim.definir_joypad(0x08); }
        if i == 133_000_000 { sim.definir_joypad(0); }
        sim.passo().unwrap();
        if i > 440_000_000 {
            let (x, y) = (sim.ler(0xff43), sim.ler(0xff42));
            if x != scx || y != scy {
                println!("passo {i} LY={} SCX {scx}->{x} SCY {scy}->{y} rol=({},{}) ctrl={:02X} zp00={:02X}",
                    sim.ler(0xff44), sim.ler(0xc812), sim.ler(0xc813), sim.ler(0xc80b), sim.ler(0xc000));
                scx = x; scy = y;
            }
        }
    }
}
