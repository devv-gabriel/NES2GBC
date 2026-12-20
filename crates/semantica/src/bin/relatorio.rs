// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Relatorio medido das etapas 1 e 2 sobre uma ROM real:
//! oraculo executando com roteiro de botoes, elevacao guiada pelo trace e
//! diferencial IR x oraculo quadro a quadro.
//!
//! Uso: cargo run --release -p semantica --bin relatorio -- <rom.nes> [quadros]

use std::process::ExitCode;
use std::time::Instant;

use semantica::interpretador_ir::MaquinaIr;
use semantica::ir_semantica::elevar;
use semantica::oraculo::Oraculo;
use semantica::roteiro_botoes;

fn hash_ram(ram: &[u8; 2048]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in ram.iter() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().collect();
    let Some(caminho) = argumentos.get(1) else {
        eprintln!("uso: relatorio <rom.nes> [quadros]");
        return ExitCode::FAILURE;
    };
    let quadros: u64 = argumentos
        .get(2)
        .and_then(|texto| texto.parse().ok())
        .unwrap_or(1800);

    let dados = match std::fs::read(caminho) {
        Ok(dados) => dados,
        Err(erro) => {
            eprintln!("nao consegui ler {caminho}: {erro}");
            return ExitCode::FAILURE;
        }
    };
    let rom = match ines::analisar(&dados) {
        Ok(rom) => rom,
        Err(erro) => {
            eprintln!("ROM invalida: {erro}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "ROM: mapper {}, PRG {} bytes, CHR {} bytes, espelhamento do cabecalho {}",
        rom.cabecalho.mapper,
        rom.prg.len(),
        rom.chr.len(),
        rom.cabecalho.espelhamento
    );

    // Etapa 1: oraculo com roteiro (titulo, Start, partida).
    let inicio = Instant::now();
    let mut oraculo = match Oraculo::novo(&rom) {
        Ok(oraculo) => oraculo,
        Err(erro) => {
            eprintln!("oraculo recusou a ROM: {erro}");
            return ExitCode::FAILURE;
        }
    };
    let somente_titulo = argumentos.iter().any(|a| a == "--somente-titulo");
    let roteiro = |quadro: u64| {
        if somente_titulo {
            0
        } else {
            roteiro_botoes(quadro)
        }
    };
    let referencias = oraculo.executar_quadros(quadros, roteiro);
    let tempo_oraculo = inicio.elapsed();
    let trace = oraculo.trace().clone();
    println!(
        "oraculo: {} quadros em {:.2?} ({:.0} quadros/s), {} instrucoes executadas, {} enderecos distintos",
        quadros,
        tempo_oraculo,
        quadros as f64 / tempo_oraculo.as_secs_f64(),
        trace.total_instrucoes,
        trace.executados.len()
    );
    for numero in [0u64, 59, 119, 179, 299, 599, 899, 1799] {
        if let Some(quadro) = referencias.get(numero as usize) {
            println!(
                "  quadro {:>4}: hash_ram {:016x} soma_ram {} pc ${:04X} efeitos {} escritas_apu {} ciclos {}",
                quadro.numero,
                hash_ram(&quadro.ram),
                quadro.ram.iter().map(|&b| b as u32).sum::<u32>(),
                quadro.pc,
                quadro.efeitos.len(),
                quadro.escritas_apu.len(),
                quadro.ciclos_cpu_no_quadro
            );
        }
    }
    println!(
        "escritas APU no periodo: {} (efeitos totais: {})",
        referencias.iter().map(|q| q.escritas_apu.len()).sum::<usize>(),
        referencias.iter().map(|q| q.efeitos.len()).sum::<usize>()
    );
    println!(
        "execucoes do handler de NMI ($F294): {}",
        trace.contagem.get(&0xf294).copied().unwrap_or(0)
    );
    println!("saltos indiretos observados no trace:");
    for (endereco, alvos) in &trace.saltos_indiretos {
        let lista: Vec<String> = alvos.iter().map(|a| format!("${a:04X}")).collect();
        println!("  ${endereco:04X} -> {}", lista.join(", "));
    }

    if let Some(posicao) = argumentos.iter().position(|a| a == "--despejar") {
        if let Some(destino) = argumentos.get(posicao + 1) {
            let mut texto = String::new();
            for quadro in &referencias {
                texto.push_str(&format!(
                    "{} {:016x} {} {:04X}\n",
                    quadro.numero,
                    hash_ram(&quadro.ram),
                    quadro.ram.iter().map(|&b| b as u32).sum::<u32>(),
                    quadro.pc
                ));
            }
            if let Err(erro) = std::fs::write(destino, texto) {
                eprintln!("nao consegui despejar em {destino}: {erro}");
                return ExitCode::FAILURE;
            }
            println!("hash de RAM por quadro despejado em {destino}");
        }
    }

    if let Some(posicao) = argumentos.iter().position(|a| a == "--despejar-ram") {
        if let Some(prefixo) = argumentos.get(posicao + 1) {
            for numero in [300usize, 600, 900] {
                if let Some(quadro) = referencias.get(numero) {
                    let destino = format!("{prefixo}-{numero}.bin");
                    if let Err(erro) = std::fs::write(&destino, quadro.ram.as_slice()) {
                        eprintln!("nao consegui despejar RAM em {destino}: {erro}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            println!("RAM dos quadros 300/600/900 despejada com prefixo {prefixo}");
        }
    }

    // Etapa 2: elevacao guiada pelo trace.
    let programa = match elevar(&rom, Some(&trace)) {
        Ok(programa) => programa,
        Err(erro) => {
            eprintln!("elevacao falhou: {erro}");
            return ExitCode::FAILURE;
        }
    };
    println!("{}", programa.relatorio.resumo());

    // Diferencial IR x oraculo, mesmo roteiro, quadro a quadro.
    let inicio = Instant::now();
    let mut maquina = match MaquinaIr::novo(&rom, programa) {
        Ok(maquina) => maquina,
        Err(erro) => {
            eprintln!("maquina IR recusou: {erro}");
            return ExitCode::FAILURE;
        }
    };
    let mut divergencias = 0u64;
    for numero in 0..quadros {
        maquina.definir_botoes(roteiro(numero));
        let quadro_ir = match maquina.executar_quadro() {
            Ok(quadro) => quadro,
            Err(erro) => {
                eprintln!("IR parou no quadro {numero}: {erro}");
                return ExitCode::FAILURE;
            }
        };
        let referencia = &referencias[numero as usize];
        if quadro_ir != *referencia {
            divergencias += 1;
            if divergencias == 1 {
                eprintln!("primeira divergencia no quadro {numero}:");
                eprintln!(
                    "  pc oraculo ${:04X} ir ${:04X}; efeitos {} x {}; escritas_apu {} x {}",
                    referencia.pc,
                    quadro_ir.pc,
                    referencia.efeitos.len(),
                    quadro_ir.efeitos.len(),
                    referencia.escritas_apu.len(),
                    quadro_ir.escritas_apu.len()
                );
                let diferentes: Vec<usize> = (0..2048)
                    .filter(|&i| referencia.ram[i] != quadro_ir.ram[i])
                    .collect();
                eprintln!(
                    "  bytes de RAM diferentes: {} (primeiros: {:?})",
                    diferentes.len(),
                    &diferentes[..diferentes.len().min(16)]
                );
            }
        }
    }
    println!(
        "diferencial IR x oraculo: {} quadros, {} divergencias, em {:.2?}",
        quadros,
        divergencias,
        inicio.elapsed()
    );
    if divergencias > 0 {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
