// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diferencial longo IR x oráculo (etapa 7).
//
// Roda vários roteiros determinísticos no oráculo, une os traces,
// eleva a IR guiada por essa união e depois repete cada roteiro
// comparando oráculo e IR quadro a quadro pelo QuadroReferencia
// inteiro: RAM, OAM, paleta, hash de VRAM, efeitos de dispositivo,
// escritas de APU, registradores e ciclos. Também conta os valores
// e transições da variável de cena observada em RAM $00; os rótulos
// semânticos das cenas não são inventados aqui.
//
// Uso: diferencial_longo <rom.nes>

use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::time::Instant;

use semantica::botoes;
use semantica::interpretador_ir::MaquinaIr;
use semantica::ir_semantica::elevar;
use semantica::oraculo::Oraculo;
use semantica::{QuadroReferencia, Trace};

struct Cenario {
    nome: &'static str,
    quadros: u64,
    roteiro: fn(u64) -> u8,
}

fn pulso(quadro: u64, inicio: u64, botao: u8) -> u8 {
    if (inicio..inicio + 10).contains(&quadro) {
        botao
    } else {
        0
    }
}

fn sem_entrada(_quadro: u64) -> u8 {
    0
}

fn partida_parada(quadro: u64) -> u8 {
    pulso(quadro, 120, botoes::START)
}

fn partida_variada(quadro: u64) -> u8 {
    semantica::roteiro_botoes(quadro)
}

fn select_uma_vez(quadro: u64) -> u8 {
    pulso(quadro, 120, botoes::SELECT) | pulso(quadro, 240, botoes::START)
}

fn select_duas_vezes(quadro: u64) -> u8 {
    pulso(quadro, 120, botoes::SELECT)
        | pulso(quadro, 240, botoes::SELECT)
        | pulso(quadro, 360, botoes::START)
}

fn exploracao(quadro: u64) -> u8 {
    // Start inicial e, depois, pulsos periódicos de todos os botões
    // de ação/menu intercalados com direções variadas. O objetivo é
    // alcançar reinícios, retorno ao título, pausa se existir e
    // novas partidas sem depender de um único caminho feliz.
    let mut botoes_pressionados = pulso(quadro, 120, botoes::START);
    if quadro >= 900 {
        let ciclo = (quadro - 900) % 1800;
        botoes_pressionados |= match ciclo {
            0..=9 => botoes::START,
            300..=309 => botoes::SELECT,
            600..=609 => botoes::A,
            900..=909 => botoes::B,
            1200..=1209 => botoes::START,
            1500..=1509 => botoes::SELECT | botoes::START,
            _ => 0,
        };
        botoes_pressionados |= match ((quadro - 900) / 45) % 8 {
            0 => botoes::DIREITA,
            1 => botoes::DIREITA | botoes::A,
            2 => botoes::CIMA,
            3 => botoes::ESQUERDA,
            4 => botoes::BAIXO,
            5 => botoes::DIREITA | botoes::B,
            6 => botoes::CIMA | botoes::A,
            _ => 0,
        };
    }
    botoes_pressionados
}

fn cenarios() -> Vec<Cenario> {
    vec![
        Cenario {
            nome: "sem-entrada",
            quadros: 3600,
            roteiro: sem_entrada,
        },
        Cenario {
            nome: "partida-parada",
            quadros: 7200,
            roteiro: partida_parada,
        },
        Cenario {
            nome: "partida-variada",
            quadros: 7200,
            roteiro: partida_variada,
        },
        Cenario {
            nome: "select-uma-vez",
            quadros: 3600,
            roteiro: select_uma_vez,
        },
        Cenario {
            nome: "select-duas-vezes",
            quadros: 3600,
            roteiro: select_duas_vezes,
        },
        Cenario {
            nome: "exploracao-menus-e-partida",
            quadros: 7200,
            roteiro: exploracao,
        },
    ]
}

fn unir_trace(destino: &mut Trace, origem: &Trace) {
    destino.executados.extend(origem.executados.iter().copied());
    for (endereco, quantidade) in &origem.contagem {
        *destino.contagem.entry(*endereco).or_default() += quantidade;
    }
    for (endereco, alvos) in &origem.saltos_indiretos {
        destino
            .saltos_indiretos
            .entry(*endereco)
            .or_default()
            .extend(alvos.iter().copied());
    }
    destino.total_instrucoes += origem.total_instrucoes;
    destino.total_quadros += origem.total_quadros;
}

#[derive(Default)]
struct EstatisticasCena {
    quadros_por_valor: BTreeMap<u8, u64>,
    transicoes: Vec<(u64, u8, u8)>,
    valores_04: BTreeSet<u8>,
    valores_70: BTreeSet<u8>,
    valores_c1: BTreeSet<u8>,
    anterior: Option<u8>,
}

impl EstatisticasCena {
    fn registrar(&mut self, quadro: &QuadroReferencia) {
        let cena = quadro.ram[0x00];
        *self.quadros_por_valor.entry(cena).or_default() += 1;
        if let Some(anterior) = self.anterior {
            if anterior != cena {
                self.transicoes.push((quadro.numero, anterior, cena));
            }
        }
        self.anterior = Some(cena);
        self.valores_04.insert(quadro.ram[0x04]);
        self.valores_70.insert(quadro.ram[0x70]);
        self.valores_c1.insert(quadro.ram[0xc1]);
    }

    fn resumo(&self) -> String {
        let valores: Vec<String> = self
            .quadros_por_valor
            .iter()
            .map(|(valor, quadros)| format!("${valor:02X}:{quadros}"))
            .collect();
        let transicoes: Vec<String> = self
            .transicoes
            .iter()
            .map(|(quadro, de, para)| format!("q{quadro}:${de:02X}->${para:02X}"))
            .collect();
        format!(
            "RAM $00 [{}]; transicoes {} [{}]; valores distintos $04={} $70={} $C1={}",
            valores.join(" "),
            self.transicoes.len(),
            transicoes.join(" "),
            self.valores_04.len(),
            self.valores_70.len(),
            self.valores_c1.len()
        )
    }
}

fn descrever_divergencia(
    cenario: &str,
    referencia: &QuadroReferencia,
    quadro_ir: &QuadroReferencia,
) {
    let ram_diferentes: Vec<usize> = (0..2048)
        .filter(|&i| referencia.ram[i] != quadro_ir.ram[i])
        .collect();
    let oam_diferentes = referencia
        .oam
        .iter()
        .zip(quadro_ir.oam.iter())
        .filter(|(a, b)| a != b)
        .count();
    eprintln!(
        "primeira divergencia em {cenario} q{}: pc oraculo ${:04X} ir ${:04X}; \
         RAM {} bytes diferentes (primeiros {:?}); OAM {} bytes; paleta igual {}; \
         hash_vram {:016x} x {:016x}; efeitos {} x {}; escritas_apu {} x {}",
        referencia.numero,
        referencia.pc,
        quadro_ir.pc,
        ram_diferentes.len(),
        &ram_diferentes[..ram_diferentes.len().min(16)],
        oam_diferentes,
        referencia.paleta == quadro_ir.paleta,
        referencia.hash_vram,
        quadro_ir.hash_vram,
        referencia.efeitos.len(),
        quadro_ir.efeitos.len(),
        referencia.escritas_apu.len(),
        quadro_ir.escritas_apu.len()
    );
}

fn main() -> ExitCode {
    let Some(caminho) = std::env::args().nth(1) else {
        eprintln!("uso: diferencial_longo <rom.nes>");
        return ExitCode::FAILURE;
    };
    let bytes = match std::fs::read(&caminho) {
        Ok(bytes) => bytes,
        Err(erro) => {
            eprintln!("nao consegui ler {caminho}: {erro}");
            return ExitCode::FAILURE;
        }
    };
    let rom = match ines::analisar(&bytes) {
        Ok(rom) => rom,
        Err(erro) => {
            eprintln!("ROM invalida: {erro}");
            return ExitCode::FAILURE;
        }
    };

    let cenarios = cenarios();
    let total_quadros: u64 = cenarios.iter().map(|cenario| cenario.quadros).sum();
    println!(
        "diferencial longo: {} cenarios, {} quadros por maquina",
        cenarios.len(),
        total_quadros
    );

    // Primeira passagem: traces e cenas do oráculo.
    let inicio = Instant::now();
    let mut trace_unido = Trace::default();
    let mut estatisticas: Vec<EstatisticasCena> = Vec::new();
    for cenario in &cenarios {
        let mut oraculo = match Oraculo::novo(&rom) {
            Ok(oraculo) => oraculo,
            Err(erro) => {
                eprintln!("oraculo recusou a ROM: {erro}");
                return ExitCode::FAILURE;
            }
        };
        let mut estatistica = EstatisticasCena::default();
        for numero in 0..cenario.quadros {
            oraculo.definir_botoes((cenario.roteiro)(numero));
            let quadro = oraculo.executar_quadro();
            estatistica.registrar(&quadro);
        }
        unir_trace(&mut trace_unido, oraculo.trace());
        println!(
            "oraculo {}: {} quadros, {} enderecos executados; {}",
            cenario.nome,
            cenario.quadros,
            oraculo.trace().executados.len(),
            estatistica.resumo()
        );
        estatisticas.push(estatistica);
    }
    println!(
        "oraculo total: {} quadros em {:.2?}; uniao {} enderecos executados, {} instrucoes",
        total_quadros,
        inicio.elapsed(),
        trace_unido.executados.len(),
        trace_unido.total_instrucoes
    );
    for (endereco, alvos) in &trace_unido.saltos_indiretos {
        let lista: Vec<String> = alvos.iter().map(|alvo| format!("${alvo:04X}")).collect();
        println!("salto indireto ${endereco:04X} -> {}", lista.join(", "));
    }

    let programa = match elevar(&rom, Some(&trace_unido)) {
        Ok(programa) => programa,
        Err(erro) => {
            eprintln!("elevacao falhou: {erro}");
            return ExitCode::FAILURE;
        }
    };
    println!("{}", programa.relatorio.resumo());

    // Segunda passagem: comparação integral, em fluxo, sem guardar
    // dezenas de milhares de quadros de referência.
    let inicio = Instant::now();
    let mut divergencias_total = 0u64;
    for cenario in &cenarios {
        let mut oraculo = match Oraculo::novo(&rom) {
            Ok(oraculo) => oraculo,
            Err(erro) => {
                eprintln!("oraculo recusou a ROM: {erro}");
                return ExitCode::FAILURE;
            }
        };
        let mut maquina_ir = match MaquinaIr::novo(&rom, programa.clone()) {
            Ok(maquina) => maquina,
            Err(erro) => {
                eprintln!("maquina IR recusou: {erro}");
                return ExitCode::FAILURE;
            }
        };
        let mut divergencias = 0u64;
        for numero in 0..cenario.quadros {
            let botoes_pressionados = (cenario.roteiro)(numero);
            oraculo.definir_botoes(botoes_pressionados);
            maquina_ir.definir_botoes(botoes_pressionados);
            let referencia = oraculo.executar_quadro();
            let quadro_ir = match maquina_ir.executar_quadro() {
                Ok(quadro) => quadro,
                Err(erro) => {
                    eprintln!("IR parou em {} q{numero}: {erro}", cenario.nome);
                    return ExitCode::FAILURE;
                }
            };
            if quadro_ir != referencia {
                if divergencias == 0 {
                    descrever_divergencia(cenario.nome, &referencia, &quadro_ir);
                }
                divergencias += 1;
            }
        }
        divergencias_total += divergencias;
        println!(
            "diferencial {}: {} quadros comparados, {} divergencias",
            cenario.nome, cenario.quadros, divergencias
        );
    }

    let valores_cena: BTreeSet<u8> = estatisticas
        .iter()
        .flat_map(|estatistica| estatistica.quadros_por_valor.keys().copied())
        .collect();
    let transicoes_total: usize = estatisticas
        .iter()
        .map(|estatistica| estatistica.transicoes.len())
        .sum();
    println!(
        "resumo: {} quadros comparados, {} divergencias, valores de RAM $00 {:?}, {} transicoes de cena, comparacao em {:.2?}",
        total_quadros,
        divergencias_total,
        valores_cena
            .iter()
            .map(|valor| format!("${valor:02X}"))
            .collect::<Vec<_>>(),
        transicoes_total,
        inicio.elapsed()
    );

    if divergencias_total > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
