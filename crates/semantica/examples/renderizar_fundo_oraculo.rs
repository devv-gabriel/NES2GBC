// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Captura do fundo (BG) do oráculo em PPM, para evidência visual de
//! ROMs que ainda não geram .gbc (ex.: MMC1 na etapa 8). Renderiza a
//! nametable $2000 com rolagem zero, CHR visível e paleta do estado
//! do oráculo; sprites não entram. Não é um emulador gráfico completo.
//!
//! Uso: cargo run --release -p semantica --example renderizar_fundo_oraculo --
//!      <rom.nes> <quadros> <saida.ppm>

use semantica::oraculo::Oraculo;

fn main() {
    let argumentos: Vec<String> = std::env::args().collect();
    let (Some(caminho), Some(quadros), Some(saida)) = (
        argumentos.get(1),
        argumentos.get(2).and_then(|t| t.parse::<u64>().ok()),
        argumentos.get(3),
    ) else {
        eprintln!("uso: renderizar_fundo_oraculo <rom.nes> <quadros> <saida.ppm>");
        std::process::exit(1);
    };
    let dados = std::fs::read(caminho).expect("ler ROM");
    let rom = ines::analisar(&dados).expect("ROM iNES valida");
    let mut oraculo = Oraculo::novo(&rom).expect("oraculo aceita a ROM");
    for _ in 0..quadros {
        oraculo.executar_quadro();
    }
    let chr = oraculo.chr_visivel();
    let nametables = oraculo.nametables();
    let paleta = oraculo.paleta();
    let padrao_bg = if oraculo.controle_ppu() & 0x10 != 0 { 0x1000 } else { 0 };
    // Cinzas por valor de pixel (0 = backdrop); a forma do padrão é a
    // evidência, não a cor exata do NES.
    let cinzas = [0u8, 85, 170, 255];
    let mut ppm = format!("P6\n256 240\n255\n").into_bytes();
    for y in 0..240usize {
        for x in 0..256usize {
            let tile = nametables[(y / 8) * 32 + x / 8] as usize;
            let linha = y % 8;
            let bit = 7 - (x % 8);
            let baixo = (chr[padrao_bg + tile * 16 + linha] >> bit) & 1;
            let alto = (chr[padrao_bg + tile * 16 + 8 + linha] >> bit) & 1;
            let pixel = (alto << 1) | baixo;
            let cor = if pixel == 0 {
                paleta[0]
            } else {
                // Paleta de fundo 0 (atributos ignorados nesta captura).
                paleta[pixel as usize]
            };
            let _ = cor;
            let cinza = cinzas[pixel as usize];
            ppm.extend_from_slice(&[cinza, cinza, cinza]);
        }
    }
    std::fs::write(saida, ppm).expect("escrever PPM");
    println!(
        "captura do oraculo: {caminho} apos {quadros} quadros -> {saida}; \
         bancos PRG {:?}, CHR 4K {:?}, cena RAM $12 = {}",
        oraculo.bancos_prg(),
        oraculo.bancos_chr_4k(),
        oraculo.ram()[0x12]
    );
}
