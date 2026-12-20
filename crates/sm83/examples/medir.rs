// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Medicao de desempenho: quadros de logica por segundo emulado.
//
// Uso: medir <rom.gbc> [passos_ate_start] [quadros_alvo]
// Roda ate o titulo, pressiona Start, e mede quantos ciclos de CPU
// (velocidade dupla) custam N quadros de logica (contador QUADRO do
// runtime em $C81A). Um quadro do GBC tem 70224 ciclos em velocidade
// normal (140448 em dupla) e dura 1/59,7275 s.
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let ate_start: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(30_000_000);
    let alvo: u16 = std::env::args()
        .nth(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let quadro = |sim: &sm83::Simulador| -> u16 {
        sim.ler(0xc81a) as u16 | ((sim.ler(0xc81b) as u16) << 8)
    };
    for i in 0..ate_start {
        if i == ate_start - 3_000_000 {
            sim.definir_joypad(0x08); // Start
        }
        if i == ate_start - 2_900_000 {
            sim.definir_joypad(0);
        }
        sim.passo().unwrap();
    }
    let quadro0 = quadro(&sim);
    let ciclos0 = sim.ciclos;
    let mut passos = 0u64;
    while quadro(&sim).wrapping_sub(quadro0) < alvo {
        sim.passo().unwrap();
        passos += 1;
        if passos > 80_000_000 {
            println!("TEMPO ESGOTADO: quadro nao avancou (armadilha/travamento)");
            break;
        }
    }
    let ciclos = sim.ciclos - ciclos0;
    let quadros_gbc = ciclos as f64 / 140_448.0;
    let segundos = quadros_gbc / 59.7275;
    println!("quadros_logica={alvo}");
    println!("ciclos_cpu_dupla={ciclos}");
    println!("ciclos_por_quadro_logica={:.0}", ciclos as f64 / alvo as f64);
    println!("quadros_gbc_por_quadro_logica={:.3}", quadros_gbc / alvo as f64);
    println!("fps_logica={:.2}", alvo as f64 / segundos);
    println!("passos_sm83={passos}");
    println!(
        "quadro0={quadro0} vblank_total={} nmi_pendente={} em_nmi={} ppu_ctrl={:02x} mascara={:02x} pc={:04x}",
        sim.ler(0xcb21),
        sim.ler(0xff80),
        sim.ler(0xcb26),
        sim.ler(0xc80b),
        sim.ler(0xc80c),
        sim.pc
    );
    println!(
        "armadilha_endereco={:04x} lcdc={:02x} ly={} ie={:02x} if={:02x}",
        sim.ler(0xcb27) as u16 | ((sim.ler(0xcb28) as u16) << 8),
        sim.ler(0xff40),
        sim.ler(0xff44),
        sim.ler(0xffff),
        sim.ler(0xff0f)
    );
}
