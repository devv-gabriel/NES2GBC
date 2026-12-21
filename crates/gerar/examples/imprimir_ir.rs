// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Imprime os blocos da IR que contêm endereços NES dados (etapa 10,
// diagnóstico dos laços quentes).
//
// Uso: imprimir_ir <rom.nes> <endereco-hex>...

fn main() {
    let caminho = std::env::args().nth(1).expect("uso: imprimir_ir <rom.nes> <hex>...");
    let alvos: Vec<u16> = std::env::args()
        .skip(2)
        .filter_map(|t| u16::from_str_radix(t.trim_start_matches('$'), 16).ok())
        .collect();
    let bytes = std::fs::read(&caminho).unwrap();
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();
    if alvos.is_empty() {
        // Modo padroes: blocos com escrita em $2007 (lacos de upload).
        for bloco in &programa.blocos {
            let texto: Vec<String> = bloco
                .nos
                .iter()
                .map(|no| format!("${:04X} {}", no.endereco, no.operacao.descrever()))
                .collect();
            if texto.iter().any(|t| t.contains("$2007")) {
                println!("== bloco ${:04X}: {}", bloco.inicio, texto.join(" ; "));
            }
        }
        return;
    }
    for bloco in &programa.blocos {
        if bloco.nos.iter().any(|no| alvos.contains(&no.endereco)) {
            println!("== bloco ${:04X} ({} nos)", bloco.inicio, bloco.nos.len());
            for no in &bloco.nos {
                println!(
                    "  ${:04X} {} | efeito {:?}",
                    no.endereco,
                    no.operacao.descrever(),
                    no.efeito
                );
            }
        }
    }
}
