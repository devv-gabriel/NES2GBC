// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Sonda de progressão (etapa 12): roda o oráculo por muitos quadros
//! com um roteiro de entrada e imprime o HUD decodificado das linhas
//! 3–4 da nametable física 0 a cada N quadros, para localizar o fim
//! da primeira fase (REST chegando a zero) e a transição seguinte.
//!
//! Uso: sonda_progressao <rom.nes> <quadros> [roteiro]
//! Roteiros: `cima` (Start e segura CIMA), `roteiro` (o do
//! diferencial), `cima-zigue` (CIMA com ESQUERDA/DIREITA alternando).

use semantica::botoes;
use semantica::oraculo::Oraculo;

fn decodificar(linha: &[u8]) -> String {
    linha
        .iter()
        .map(|&tile| {
            if (0x20..0x7f).contains(&tile) {
                tile as char
            } else if tile == 0 {
                ' '
            } else {
                '#'
            }
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let caminho = &args[1];
    let quadros: u64 = args[2].parse().unwrap();
    let roteiro = args.get(3).map(String::as_str).unwrap_or("cima");
    let bytes = std::fs::read(caminho).unwrap();
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = Oraculo::novo(&rom).unwrap();
    let mut anterior = String::new();
    let mut botoes_gravados: Vec<u8> = Vec::new();
    for quadro in 0..quadros {
        let botoes_pressionados = match roteiro {
            "roteiro" => semantica::roteiro_botoes(quadro),
            "cima-zigue" => {
                if (360..=369).contains(&quadro) {
                    botoes::START
                } else if quadro > 369 {
                    botoes::CIMA
                        | if (quadro / 90) % 2 == 0 {
                            botoes::ESQUERDA
                        } else {
                            botoes::DIREITA
                        }
                } else {
                    0
                }
            }
            "cima-pula" => {
                if (360..=369).contains(&quadro) {
                    botoes::START
                } else if quadro > 369 {
                    botoes::CIMA | if quadro % 45 < 8 { botoes::A } else { 0 }
                } else {
                    0
                }
            }
            "zigue-pula" => {
                if (360..=369).contains(&quadro) {
                    botoes::START
                } else if quadro > 369 {
                    botoes::CIMA
                        | if quadro % 45 < 8 { botoes::A } else { 0 }
                        | if (quadro / 70) % 2 == 0 {
                            botoes::ESQUERDA
                        } else {
                            botoes::DIREITA
                        }
                } else {
                    0
                }
            }
            _ => {
                if (360..=369).contains(&quadro) {
                    botoes::START
                } else if quadro > 369 {
                    botoes::CIMA
                } else {
                    0
                }
            }
        };
        let botoes_pressionados = if roteiro.starts_with("controlador") {
            if (360..=369).contains(&quadro) {
                botoes::START
            } else if quadro <= 369 {
                0
            } else {
                // Controlador por realimentação: lê SPEED do HUD e a
                // posição do pinguim na OAM. Caído (SPEED vazio):
                // alterna ESQUERDA/DIREITA rápido para sair do buraco.
                // Correndo: CIMA, pula periodicamente e recentra.
                let nt = oraculo.nametables();
                let barras = nt[4 * 32 + 25..4 * 32 + 29]
                    .iter()
                    .filter(|&&t| t != 0)
                    .count();
                // Buraco próximo: tiles 3A-3F nas linhas 20-27.
                let mut buraco_perto = false;
                for linha in 20..28 {
                    if nt[linha * 32..linha * 32 + 32]
                        .iter()
                        .any(|&t| (0x3a..=0x3f).contains(&t))
                    {
                        buraco_perto = true;
                    }
                }
                if barras == 0 && quadro > 900 {
                    match roteiro {
                        "controlador-esq" => botoes::ESQUERDA,
                        "controlador-dir" => botoes::DIREITA,
                        "controlador-a" => botoes::A,
                        "controlador-cima-a" => botoes::CIMA | botoes::A,
                        _ => {
                            if quadro % 2 == 0 {
                                botoes::ESQUERDA
                            } else {
                                botoes::DIREITA
                            }
                        }
                    }
                } else if buraco_perto && roteiro == "controlador-pula-buraco" {
                    botoes::CIMA | botoes::A
                } else {
                    let oam = oraculo.oam();
                    let mut x_pinguim = 128i32;
                    for i in 0..64 {
                        let (y, x) = (oam[i * 4] as i32, oam[i * 4 + 3] as i32);
                        if (190..220).contains(&y) && (40..220).contains(&x) {
                            x_pinguim = x;
                            break;
                        }
                    }
                    botoes::CIMA
                        | if quadro % 40 < 8 { botoes::A } else { 0 }
                        | if x_pinguim < 110 {
                            botoes::DIREITA
                        } else if x_pinguim > 140 {
                            botoes::ESQUERDA
                        } else {
                            0
                        }
                }
            }
        } else {
            botoes_pressionados
        };
        botoes_gravados.push(botoes_pressionados);
        oraculo.definir_botoes(botoes_pressionados);
        oraculo.executar_quadro();
        if quadro % 60 == 0 || quadro + 1 == quadros {
            let nt = oraculo.nametables();
            let hud = format!(
                "{} | {}",
                decodificar(&nt[3 * 32..4 * 32]).trim(),
                decodificar(&nt[4 * 32..5 * 32]).trim()
            );
            if hud != anterior {
                println!(
                    "quadro {quadro} ctrl ${:02X} mascara ${:02X} HUD: {hud}",
                    oraculo.controle_ppu(),
                    oraculo.mascara_ppu()
                );
                anterior = hud;
            }
        }
    }
    if let Some(caminho_botoes) = args.get(4) {
        std::fs::write(caminho_botoes, &botoes_gravados).unwrap();
        println!("botoes gravados: {} quadros -> {caminho_botoes}", botoes_gravados.len());
    }
    // Estado final: RAM inteira em hexadecimal compacto por linha de
    // 32 bytes, para comparar com a sombra do GBC.
    println!("RAM final:");
    for (indice, trecho) in oraculo.ram().chunks(32).enumerate() {
        let hex: Vec<String> = trecho.iter().map(|b| format!("{b:02x}")).collect();
        println!("  ${:04X}: {}", indice * 32, hex.join(" "));
    }
}
