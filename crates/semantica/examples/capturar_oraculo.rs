// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Captura o estado grafico do oraculo NES e estatisticas da APU.
//! Uso: capturar_oraculo <rom.nes> <quadro> <saida.bin>
//! Roteiro: sem entrada ate o quadro 119, Start 120-129, depois sem
//! entrada (cena comparavel a do GBC com Start no titulo).
use semantica::oraculo::Oraculo;
use semantica::botoes;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let caminho = &args[1];
    let quadro_alvo: u64 = args[2].parse().unwrap();
    let saida = &args[3];
    let bytes = std::fs::read(caminho).unwrap();
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = Oraculo::novo(&rom).unwrap();
    let mut quadros_com_apu = 0u64;
    let mut escritas_apu = 0usize;
    let mut mudancas_nota = 0usize;
    for quadro in 0..=quadro_alvo {
        oraculo.definir_botoes(if (360..=369).contains(&quadro) { botoes::START } else { 0 });
        let referencia = oraculo.executar_quadro();
        if quadro >= 600 {
            if !referencia.escritas_apu.is_empty() { quadros_com_apu += 1; }
            escritas_apu += referencia.escritas_apu.len();
            mudancas_nota += referencia.escritas_apu.iter()
                .filter(|(r, _)| matches!(r, 0x4002 | 0x4003 | 0x4006 | 0x4007 | 0x400a | 0x400b))
                .count();
        }
    }
    let mut dump = Vec::new();
    dump.extend_from_slice(&[oraculo.controle_ppu(), oraculo.mascara_ppu(), oraculo.loopy_x()]);
    dump.extend_from_slice(&oraculo.loopy_v().to_le_bytes());
    dump.extend_from_slice(&oraculo.loopy_t().to_le_bytes());
    dump.extend_from_slice(oraculo.paleta());
    dump.extend_from_slice(oraculo.oam());
    dump.extend_from_slice(oraculo.nametables());
    dump.extend_from_slice(oraculo.chr());
    std::fs::write(saida, dump).unwrap();
    println!("quadro {} controle ${:02X} mascara ${:02X} v ${:04X} t ${:04X} x {}",
        quadro_alvo, oraculo.controle_ppu(), oraculo.mascara_ppu(),
        oraculo.loopy_v(), oraculo.loopy_t(), oraculo.loopy_x());
    println!("apu desde 600: quadros_com_escrita {} escritas {} mudancas_nota {}",
        quadros_com_apu, escritas_apu, mudancas_nota);
    // Sprites visiveis e limite por linha (politica 64->40, 10/linha).
    let oam = oraculo.oam();
    let altura = if oraculo.controle_ppu() & 0x20 != 0 { 16 } else { 8 };
    let mut visiveis = 0;
    let mut max_linha = 0;
    for linha in 0..240i32 {
        let n = (0..64).filter(|i| {
            let y = oam[i * 4] as i32 + 1;
            linha >= y && linha < y + altura
        }).count();
        max_linha = max_linha.max(n);
    }
    for i in 0..64 {
        let y = oam[i * 4];
        if y < 240 { visiveis += 1; }
    }
    println!("sprites: visiveis {} max_por_linha {} altura {}", visiveis, max_linha, altura);
}
