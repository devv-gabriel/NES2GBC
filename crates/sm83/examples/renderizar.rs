// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

fn main() {
    let caminho = std::env::args().nth(1).unwrap();
    let passos: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(20_000_000);
    let saida = std::env::args().nth(3).unwrap_or_else(|| "/tmp/quadro.ppm".into());
    let rom = std::fs::read(&caminho).unwrap();
    let mut sim = sm83::Simulador::novo(rom);
    let start_em: Option<usize> = std::env::args().nth(4).and_then(|s| s.parse().ok());
    for i in 0..passos {
        if Some(i) == start_em { sim.definir_joypad(0x08); } // Start
        let botoes: u8 = std::env::args().nth(5).and_then(|s| u8::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
        if start_em.map(|s| s + 3_000_000) == Some(i) { sim.definir_joypad(botoes); }
        sim.passo().unwrap();
    }
    while sim.ler(0xff44) != 144 { sim.passo().unwrap(); }
    let scx = sim.ler(0xff43) as usize;
    let scy = sim.ler(0xff42) as usize;
    sim.escrever(0xff40, 0);
    // Tiles e mapa dos dois bancos
    let mut vram = [[0u8; 8192]; 2];
    for banco in 0..2u8 {
        sim.escrever(0xff4f, banco);
        for i in 0..8192u16 { vram[banco as usize][i as usize] = sim.ler(0x8000 + i); }
    }
    sim.escrever(0xff70, 1);
    let mut paleta = [0u8; 32];
    for i in 0..32u16 { paleta[i as usize] = sim.ler(0xc820 + i); }
    // Paleta NES aproximada (RGB)
    const CORES: [(u8,u8,u8); 64] = [
        (84,84,84),(0,30,116),(8,16,144),(48,0,136),(68,0,100),(92,0,48),(84,4,0),(60,24,0),
        (32,42,0),(8,58,0),(0,64,0),(0,60,0),(0,50,60),(0,0,0),(0,0,0),(0,0,0),
        (152,150,152),(8,76,196),(48,50,236),(92,30,228),(136,20,176),(160,20,100),(152,34,32),(120,60,0),
        (84,90,0),(40,114,0),(8,124,0),(0,118,40),(0,102,120),(0,0,0),(0,0,0),(0,0,0),
        (236,238,236),(76,154,236),(120,124,236),(176,98,236),(228,84,236),(236,88,180),(236,106,100),(212,136,32),
        (160,170,0),(116,196,0),(76,208,32),(56,204,108),(56,180,204),(60,60,60),(0,0,0),(0,0,0),
        (236,238,236),(168,204,236),(188,188,236),(212,178,236),(236,174,236),(236,174,212),(236,180,176),(228,196,144),
        (204,210,120),(180,222,120),(168,226,144),(152,226,180),(160,214,228),(160,162,160),(0,0,0),(0,0,0),
    ];
    let mut oam = [0u8; 160];
    for i in 0..160u16 { oam[i as usize] = sim.ler(0xfe00 + i); }
    println!("oam nao-zero: {}", (0..40).filter(|&s| oam[s*4] != 0).map(|s| format!("{}:y{} x{} t{:02X} a{:02X}", s, oam[s*4], oam[s*4+1], oam[s*4+2], oam[s*4+3])).collect::<Vec<_>>().join(" "));
    println!("paleta: {}", paleta.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "));
    let escala = 3usize;
    let (largura, altura) = (160 * escala, 144 * escala);
    let mut ppm = format!("P6\n{largura} {altura}\n255\n").into_bytes();
    for y in 0..144usize {
        for _ in 0..escala {
            for x in 0..160usize {
                let mx = (x + scx) % 256;
                let my = (y + scy) % 256;
                let tile = vram[0][0x1800 + (my / 8) * 32 + mx / 8] as usize;
                let attr = vram[1][0x1800 + (my / 8) * 32 + mx / 8];
                let banco = (attr >> 3) & 1;
                let pal = (attr & 7) as usize;
                let linha = my % 8;
                let bit = 7 - (mx % 8);
                let baixo = (vram[banco as usize][tile * 16 + linha * 2] >> bit) & 1;
                let alto = (vram[banco as usize][tile * 16 + linha * 2 + 1] >> bit) & 1;
                let cor_idx = (alto << 1) | baixo;
                let mut nes = if cor_idx == 0 { paleta[0] } else { paleta[pal * 4 + cor_idx as usize] };
                // Sprites por cima (sem prioridade/flip por ora)
                for s in 0..40usize {
                    let sy = oam[s * 4] as i32 - 16;
                    let sx = oam[s * 4 + 1] as i32 - 8;
                    if sy <= y as i32 && (y as i32) < sy + 8 && sx <= x as i32 && (x as i32) < sx + 8 {
                        let stile = oam[s * 4 + 2] as usize;
                        let sattr = oam[s * 4 + 3];
                        let sbanco = ((sattr >> 3) & 1) as usize;
                        let spal = (sattr & 3) as usize;
                        let mut slinha = (y as i32 - sy) as usize;
                        let mut sbit = 7 - (x as i32 - sx) as usize;
                        if sattr & 0x40 != 0 { slinha = 7 - slinha; }
                        if sattr & 0x20 != 0 { sbit = 7 - sbit; }
                        let sbaixo = (vram[sbanco][stile * 16 + slinha * 2] >> sbit) & 1;
                        let salto = (vram[sbanco][stile * 16 + slinha * 2 + 1] >> sbit) & 1;
                        let scor = (salto << 1) | sbaixo;
                        if scor != 0 { nes = paleta[16 + spal * 4 + scor as usize]; }
                    }
                }
                let (r, g, b) = CORES[(nes & 0x3f) as usize];
                for _ in 0..escala { ppm.extend_from_slice(&[r, g, b]); }
            }
        }
    }
    std::fs::write(&saida, ppm).unwrap();
    println!("quadro em {saida} scx={scx} scy={scy}");
}
