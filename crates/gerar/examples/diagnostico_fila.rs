// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Diagnóstico da fila de NMI e do laço de espera (etapa 7): separa
// trabalho de espera na carga fixa (600 quadros de lógica desde o
// Start) e mostra a distribuição do intervalo entre entregas.
//
// Uso: diagnostico_fila <rom.nes> [endereco-espera-hex]

use std::collections::BTreeMap;

fn avancar_logica(sim: &mut sm83::Simulador, alvo: u32) {
    let mut contados = 0u32;
    let mut anterior = sim.ler(0xc81a);
    let mut passos = 0u64;
    while contados < alvo {
        sim.passo().expect("simulador SM83 parou");
        passos += 1;
        assert!(passos < 500_000_000, "carga fixa nao avancou");
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            contados += atual.wrapping_sub(anterior) as u32;
            anterior = atual;
        }
    }
}

fn main() {
    let caminho = std::env::args()
        .nth(1)
        .expect("uso: diagnostico_fila <rom.nes> [endereco-espera-hex]");
    let bytes = std::fs::read(&caminho).expect("nao consegui ler a ROM");
    let rom = ines::analisar(&bytes).expect("ROM invalida");

    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).expect("oraculo recusou a ROM");
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).expect("elevacao falhou");
    let resultado =
        gerar::gerar_semantico(&rom, &programa, Some((&trace, 1800))).expect("geracao falhou");
    let mapa_codigo = resultado.mapa_codigo.clone();

    let mut sim = sm83::Simulador::novo(resultado.rom_gbc.clone());
    avancar_logica(&mut sim, 360);
    sim.definir_joypad(0x08); // Start
    avancar_logica(&mut sim, 10);
    sim.definir_joypad(0);

    // Nó de espera principal do Antarctic Adventure. Outro jogo pode
    // informar o endereço do seu JMP-para-si-mesmo dominante.
    let espera_nes: u16 = std::env::args()
        .nth(2)
        .and_then(|texto| u16::from_str_radix(texto.trim_start_matches('$'), 16).ok())
        .unwrap_or(0xf291);
    let (banco_espera, endereco_espera) = mapa_codigo
        .iter()
        .find(|(_, _, nes)| *nes == espera_nes)
        .map(|(banco, endereco, _)| (*banco, *endereco))
        .expect("no de espera fora do mapa de codigo");
    println!("espera ${espera_nes:04X} = banco {banco_espera} ${endereco_espera:04X}");

    let rotulos = resultado.rotulos_runtime.clone();
    let vigiadas: Vec<(u16, String)> = [
        "despachar",
        "aplicar_oam",
        "escrever_ppu_dados",
        "ler_ppu_estado",
        "aplicar_video",
        "copiar_janela",
        "copiar_hud",
        "decidir_hud",
        "aplicar_apu",
        "ler_memoria",
        "escrever_memoria",
        "ler_rom_direto",
        "verificar_interrupcao",
        "rotina_vblank",
        "empilhar_a",
        "desempilhar_a",
        "transferir_janela_gdma",
        "aplicar_paletas",
        "escrever_dma_oam",
        "sincronizar_rolagem_loopy",
        "endereco_sombra_nametable",
    ]
    .iter()
    .filter_map(|nome| rotulos.get(*nome).map(|endereco| (*endereco, nome.to_string())))
    .collect();

    let ciclos0 = sim.ciclos;
    let mut ultimo_quadro_ciclo = sim.ciclos;
    let mut contados = 0u32;
    let mut ciclos_espera = 0u64;
    let mut intervalos: Vec<u64> = Vec::new();
    let mut intervalos_idx: Vec<(u64, u32)> = Vec::new();
    let mut entradas: BTreeMap<String, u64> = BTreeMap::new();
    let mut pendente_na_entrega: BTreeMap<u8, u64> = BTreeMap::new();
    let mut sp_minimo = 0xffffu16;
    let mut profundidade_maxima = 0u8;
    let mut anterior = sim.ler(0xc81a);

    while contados < 600 {
        let pc = sim.pc;
        let na_espera = pc >= endereco_espera
            && pc < endereco_espera + 64
            && sim.banco_rom_atual() as u8 == banco_espera
            && {
                let indice = mapa_codigo
                    .partition_point(|(banco, endereco, _)| (*banco, *endereco) <= (banco_espera, pc));
                indice > 0 && mapa_codigo[indice - 1].2 == espera_nes
            };
        for (endereco, nome) in &vigiadas {
            if pc == *endereco {
                *entradas.entry(nome.clone()).or_default() += 1;
            }
        }
        sp_minimo = sp_minimo.min(sim.sp);
        profundidade_maxima = profundidade_maxima.max(sim.ler(0xff8f));

        let ciclos = sim.passo().expect("simulador SM83 parou") as u64;
        if na_espera {
            ciclos_espera += ciclos;
        }
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            let delta = atual.wrapping_sub(anterior) as u32;
            contados += delta;
            anterior = atual;
            let intervalo = sim.ciclos - ultimo_quadro_ciclo;
            intervalos.push(intervalo);
            intervalos_idx.push((intervalo, contados));
            ultimo_quadro_ciclo = sim.ciclos;
            *pendente_na_entrega.entry(sim.ler(0xff80) & 0x3f).or_default() += 1;
        }
    }

    let total = sim.ciclos - ciclos0;
    println!(
        "total {} T = {:.0} T/quadro; espera {} T = {:.0} T/quadro; trabalho {:.0} T/quadro",
        total,
        total as f64 / 600.0,
        ciclos_espera,
        ciclos_espera as f64 / 600.0,
        (total - ciclos_espera) as f64 / 600.0
    );
    println!("pendente apos entrega: {pendente_na_entrega:?}");

    intervalos.sort_unstable();
    let quantidade = intervalos.len();
    println!(
        "intervalo entre quadros de logica (T): min {} p25 {} mediana {} p75 {} p95 {} max {}",
        intervalos[0],
        intervalos[quantidade / 4],
        intervalos[quantidade / 2],
        intervalos[3 * quantidade / 4],
        intervalos[19 * quantidade / 20],
        intervalos[quantidade - 1]
    );
    intervalos_idx.sort_by_key(|(intervalo, _)| std::cmp::Reverse(*intervalo));
    println!(
        "piores intervalos (T @ quadro de logica): {:?}",
        &intervalos_idx[..15.min(intervalos_idx.len())]
    );
    let excesso: u64 = intervalos.iter().map(|i| i.saturating_sub(140_448)).sum();
    let folga: u64 = intervalos.iter().map(|i| 140_448u64.saturating_sub(*i)).sum();
    println!("excesso sobre o periodo: {excesso} T; folga abaixo: {folga} T");
    let acima = intervalos.iter().filter(|&&i| i > 140_448).count();
    println!("intervalos acima do periodo GBC (140448 T): {acima}/{quantidade}");

    for (nome, quantidade) in &entradas {
        println!("entradas {nome}: {quantidade} ({:.1}/quadro)", *quantidade as f64 / 600.0);
    }
    println!("profundidade JSR maxima: {profundidade_maxima}");
    println!(
        "SP minimo na partida: ${sp_minimo:04X} ({} bytes de pilha)",
        0xfffe - sp_minimo
    );
}
