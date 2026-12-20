// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(2_000_000);
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let mut s_anterior = 0xffu8;
    for i in 0..passos {
        if let Err(e) = sim.passo() { println!("erro no passo {i}: {e} pc={:04X}", sim.pc); break; }
        let s_agora = sim.ler(0xff85);
        if i > 100000 && s_agora < s_anterior.wrapping_sub(8) && s_anterior > 0x80 {
            println!("S SALTOU passo {i} {s_anterior:02X}->{s_agora:02X} pc_gbc={:04X}", sim.pc);
            println!("regs A={:02X} B={:02X} C={:02X} D={:02X} E={:02X} H={:02X} L={:02X} SP={:04X}",
                sim.a, sim.b, sim.c, sim.d, sim.e, sim.h, sim.l, sim.sp);
            println!("historico2: {}", (0..16u16).map(|j| format!("${:02X}{:02X}", sim.ler(0xcb31 + j * 2), sim.ler(0xcb30 + j * 2))).collect::<Vec<_>>().join(" "));
            break;
        }
        s_anterior = s_agora;
        if sim.ler(0xff85) < 0x80 && sim.ler(0xff85) != 0 {
            println!("PILHA FUNDA passo {i} S={:02X} historico: {}", sim.ler(0xff85),
                (0..16u16).map(|j| format!("${:02X}{:02X}", sim.ler(0xcb31 + j * 2), sim.ler(0xcb30 + j * 2))).collect::<Vec<_>>().join(" "));
            break;
        }
        if sim.ler(0xcb27) != 0 || sim.ler(0xcb28) != 0 {
            sim.escrever(0xff70, 1);
            println!("ARMADILHA no passo {i} destino=${:02X}{:02X} S={:02X} zp00={:02X} pilha: {}",
                sim.ler(0xcb28), sim.ler(0xcb27), sim.ler(0xff85), sim.ler(0xc000),
                (0x100..0x200u16).map(|j| format!("{:02X}", sim.ler(0xc000 + j))).collect::<Vec<_>>().join(" "));
            println!("historico: {}", (0..16u16).map(|j| format!("${:02X}{:02X}", sim.ler(0xcb31 + j * 2), sim.ler(0xcb30 + j * 2))).collect::<Vec<_>>().join(" "));
            break;
        }
        if i % 500_000 == 499_999 {
            sim.escrever(0xff70, 1);
            println!("passo {} pc_gbc={:04X} A={:02X} X={:02X} Y={:02X} S={:02X} zp00-0f: {}",
                i + 1, sim.pc, sim.ler(0xff82), sim.ler(0xff83), sim.ler(0xff84), sim.ler(0xff85),
                (0..16u16).map(|j| format!("{:02X}", sim.ler(0xc000 + j))).collect::<Vec<_>>().join(" "));
            println!("  pc_nes=${:02X}{:02X} em_nmi={} pendente={}", sim.ler(0xcb41), sim.ler(0xcb40), sim.ler(0xcb26), sim.ler(0xc80a));
            println!("  zp50-5f: {} pilha01f0: {}",
                (0x50..0x60u16).map(|j| format!("{:02X}", sim.ler(0xc000 + j))).collect::<Vec<_>>().join(" "),
                (0x1f0..0x200u16).map(|j| format!("{:02X}", sim.ler(0xc000 + j))).collect::<Vec<_>>().join(" "));
        }
    }
    println!("pc={:04X} ciclos={} lcdc={:02X} scy={} scx={} ly={}",
        sim.pc, sim.ciclos, sim.ler(0xff40), sim.ler(0xff42), sim.ler(0xff43), sim.ler(0xff44));
    // Estado do NES na WRAM banco 1 (SVBK=1 para ler via mapa)
    sim.escrever(0xff70, 1);
    println!("base_x={} base_y={} video_x0={} video_y0={} t=${:02X}{:02X}",
        sim.ler(0xcb15) as u16 | ((sim.ler(0xcb16) as u16) << 8),
        sim.ler(0xcb17) as u16 | ((sim.ler(0xcb18) as u16) << 8),
        sim.ler(0xcb05), sim.ler(0xcb06), sim.ler(0xcb23), sim.ler(0xcb22));
    println!("armadilha destino NES: ${:02X}{:02X}", sim.ler(0xcb28), sim.ler(0xcb27));
    println!("video_sujo={:02X} em_nmi={} vblank_total={}", sim.ler(0xc819), sim.ler(0xcb26), sim.ler(0xcb1c));
    println!("ctrl={:02X} mascara={:02X} rolx={} roly={} nmi_pendente={} quadro={}",
        sim.ler(0xc80b), sim.ler(0xc80c), sim.ler(0xc812), sim.ler(0xc813), sim.ler(0xc80a),
        sim.ler(0xc81a) as u16 | ((sim.ler(0xc81b) as u16) << 8));
    print!("paleta NES:");
    for i in 0..32 { print!(" {:02X}", sim.ler(0xc820 + i)); }
    println!();
    sim.escrever(0xff40, 0); // LCD desligada: leitura de VRAM liberada
    // Mapa de tiles banco 0 e atributos banco 1
    for banco in 0..2u8 {
        sim.escrever(0xff4f, banco);
        let mut nao_zero = 0;
        for i in 0..1024u16 { if sim.ler(0x9800 + i) != 0 { nao_zero += 1; } }
        println!("mapa $9800 banco {banco}: {nao_zero}/1024 nao-zero; primeiros 64:");
        for linha in 0..4 {
            for col in 0..32u16 { print!("{:02X} ", sim.ler(0x9800 + linha * 32 + col)); }
            println!();
        }
    }
    sim.escrever(0xff70, 2);
    for fisica in 0..2u16 {
        println!("-- nametable fisica {fisica}");
        for linha in 0..30u16 {
            println!("{}", (0..32u16).map(|j| format!("{:02X}", sim.ler(0xd000 + fisica * 0x400 + linha * 32 + j))).collect::<Vec<_>>().join(" "));
        }
    }
    let mut nz = 0;
    for i in 0..2048u16 { if sim.ler(0xd000 + i) != 0 { nz += 1; } }
    println!("atributos sombra: {}", (0..64u16).map(|i| format!("{:02X}", sim.ler(0xd000 + 0x3c0 + i))).collect::<Vec<_>>().join(" "));
    println!("sombra nametables banco2: {nz}/2048 nao-zero, primeiros 64: {}",
        (0..64u16).map(|j| format!("{:02X}", sim.ler(0xd000 + j))).collect::<Vec<_>>().join(" "));
    sim.escrever(0xff70, 1);
    sim.escrever(0xff4f, 0);
    for linha in 0..32u16 {
        let mapa = (0..32u16).filter(|j| sim.ler(0x9800 + linha * 32 + j) != 0).count();
        print!("mapa{linha}={mapa} ");
    }
    println!();
    for linha in 0..32u16 {
        let buf = (0..32u16).filter(|j| sim.ler(0xcc00 + linha * 32 + j) != 0).count();
        println!("linha {linha}: buffer {buf} nao-zero primeiro={:02X}", sim.ler(0xcc00 + linha * 32));
    }
    println!("janela buffer CC00: {}", (0..32u16).map(|j| format!("{:02X}", sim.ler(0xcc00 + j))).collect::<Vec<_>>().join(" "));
    sim.escrever(0xff4f, 0);
    println!("tile0 VRAM: {}", (0..16u16).map(|j| format!("{:02X}", sim.ler(0x8000 + j))).collect::<Vec<_>>().join(" "));
    // OAM
    print!("oam:");
    for i in 0..32u16 { print!(" {:02X}", sim.ler(0xfe00 + i)); }
    println!();
}
