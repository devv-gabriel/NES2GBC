// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnostico temporario 0.5.4: onde o PC fica quando QUADRO para.
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let quadro = |s: &sm83::Simulador| s.ler(0xc81a) as u16 | (s.ler(0xc81b) as u16) << 8;
    let mut ultimo_quadro = 0u16;
    let mut passo_ultimo = 0usize;
    let mut historico: Vec<(u16,u8,u8,u8,u8,u16)> = Vec::new();
    for i in 0..200_000_000usize {
        if quadro(&sim) != ultimo_quadro { ultimo_quadro = quadro(&sim); passo_ultimo = i; }
        if i - passo_ultimo > 20_000_000 {
            println!("QUADRO parado em {} desde passo {}", ultimo_quadro, passo_ultimo);
            break;
        }
        if sim.pc < 0x0100 && sim.pc != 0x0040 && sim.pc != 0x0048 {
            println!("PC anormal {:04X} passo {i} sp={:04X} b={:02X} c={:02X} d={:02X} e={:02X} quadro={}",
                sim.pc, sim.sp, sim.b, sim.c, sim.d, sim.e, quadro(&sim));
            for (pc,b,c,d,e,sp) in historico.iter().rev().take(120).collect::<Vec<_>>().iter().rev() {
                println!("  pc {:04X} b={:02X} c={:02X} d={:02X} e={:02X} sp={:04X}", pc,b,c,d,e,sp);
            }
            return;
        }
        historico.push((sim.pc, sim.b, sim.c, sim.d, sim.e, sim.sp));
        if historico.len() > 20000 { historico.remove(0); }
        if let Err(e) = sim.passo() {
            println!("erro passo {i}: {e} pc={:04X} sp={:04X} b={:02X} c={:02X} d={:02X} e={:02X} quadro={}",
                sim.pc, sim.sp, sim.b, sim.c, sim.d, sim.e, quadro(&sim));
            for (pc,b,c,d,e,sp) in historico.iter().rev().take(20000).collect::<Vec<_>>().iter().rev() {
                println!("  pc {:04X} b={:02X} c={:02X} d={:02X} e={:02X} sp={:04X}", pc,b,c,d,e,sp);
            }
            return;
        }
    }
    println!("pc={:04X} sp={:04X} b={:02X} c={:02X} d={:02X} e={:02X} em_nmi={} nmi_pend={} mascara={:02X} ctrl={:02X} s={:02X} zp04={:02X}",
        sim.pc, sim.sp, sim.b, sim.c, sim.d, sim.e, sim.ler(0xcb26), sim.ler(0xff80),
        sim.ler(0xc80c), sim.ler(0xc80b), sim.ler(0xff85), sim.ler(0xc004));
    // PCs distintos no trecho final, em ordem de primeira aparicao
    let mut vistos = Vec::new();
    for (pc,b,c,d,e,sp) in &historico {
        if !vistos.contains(pc) { vistos.push(*pc); println!("pc {:04X} b={:02X} c={:02X} d={:02X} e={:02X} sp={:04X}", pc,b,c,d,e,sp); }
    }
    println!("passos no trecho: {}", historico.len());
}
