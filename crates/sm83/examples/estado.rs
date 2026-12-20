// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnostico local: despeja o estado semantico do NES (sombra da PPU)
// apos N passos, para renderizar em Python com semantica NES pura e
// separar "jogo errado" de "apresentacao GBC errada".
fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(20_000_000);
    let saida = std::env::args().nth(3).unwrap_or_else(|| "/tmp/estado.bin".into());
    let start_em: Option<usize> = std::env::args().nth(4).and_then(|s| s.parse().ok());
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    for i in 0..passos {
        if let Some(s) = start_em {
            if i == s { sim.definir_joypad(0x08); } // Start
            if i == s + 3_000_000 { sim.definir_joypad(0); }
        }
        if let Err(e) = sim.passo() { println!("erro passo {i}: {e} pc={:04X}", sim.pc); break; }
        if sim.ler(0xcb27) != 0 || sim.ler(0xcb28) != 0 {
            println!("ARMADILHA passo {i} destino=${:02X}{:02X}", sim.ler(0xcb28), sim.ler(0xcb27));
            break;
        }
    }
    sim.escrever(0xff70, 1);
    let mut dados = Vec::new();
    // ctrl, mascara, rolx, roly, zp00, quadro_lo, quadro_hi, nmi_pendente
    for end in [0xc80bu16, 0xc80c, 0xc812, 0xc813, 0xc000, 0xc81a, 0xc81b, 0xc80a] {
        dados.push(sim.ler(end));
    }
    for i in 0..32u16 { dados.push(sim.ler(0xc820 + i)); } // paleta
    for i in 0..256u16 { dados.push(sim.ler(0xc900 + i)); } // OAM NES
    for i in 0..256u16 { dados.push(sim.ler(0xc000 + i)); } // zp
    sim.escrever(0xff70, 2);
    for i in 0..4096u16 { dados.push(sim.ler(0xd000 + i)); } // sombra NT 4KiB
    while sim.ler(0xff44) < 144 { sim.passo().unwrap(); }
    for i in 0..160u16 { dados.push(sim.ler(0xfe00 + i)); } // OAM GBC
    sim.escrever(0xff40, 0);
    for banco in 0..2u8 {
        sim.escrever(0xff4f, banco);
        for i in 0..1024u16 { dados.push(sim.ler(0x9800 + i)); } // mapa VRAM
    }
    std::fs::write(&saida, dados).unwrap();
    println!("estado em {saida}");
}
