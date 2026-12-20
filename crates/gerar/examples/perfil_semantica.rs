// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Perfil de ciclos do caminho semantico: onde os ciclos T vao na
// partida (600 quadros de logica desde o Start, mesma carga do
// medir3.py no PyBoy). Atribui cada instrucao SM83 a rotina do
// runtime/shim mais proxima (banco 0) ou ao codigo rebaixado do jogo
// (bancos), usando os rotulos que a geracao devolve.
//
// Uso: perfil_semantica <rom.nes>
use std::collections::BTreeMap;

fn main() {
    let caminho = std::env::args().nth(1).expect("uso: perfil_semantica <rom.nes>");
    let bytes = std::fs::read(&caminho).unwrap();
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();
    let resultado = gerar::gerar_semantico(&rom, &programa, Some((&trace, 1800))).unwrap();
    println!("{}", resultado.relatorio);

    // Rotulos ordenados por endereco (banco 0).
    let mut rotulos: Vec<(u16, String)> = resultado
        .rotulos_runtime
        .iter()
        .map(|(nome, endereco)| (*endereco, nome.clone()))
        .collect();
    rotulos.sort();
    rotulos.dedup_by(|a, b| a.0 == b.0);

    let mut sim = sm83::Simulador::novo(resultado.rom_gbc.clone());
    let quadro = |sim: &sm83::Simulador| -> u16 {
        sim.ler(0xc81a) as u16 | ((sim.ler(0xc81b) as u16) << 8)
    };
    // Titulo ate 360 quadros de logica, Start por 10 quadros de
    // logica (alinhado por logica, como no medir4.py: alinhar por
    // quadros GBC muda a fase do jogo quando a velocidade muda).
    let mut lo_anterior_titulo = sim.ler(0xc81a);
    let mut quadros_titulo: u32 = 0;
    let mut avancar_logica = |sim: &mut sm83::Simulador, alvo: u32| {
        let mut contados = 0u32;
        while contados < alvo {
            sim.passo().unwrap();
            let lo = sim.ler(0xc81a);
            if lo != lo_anterior_titulo {
                let delta = lo.wrapping_sub(lo_anterior_titulo) as u32;
                contados += delta;
                quadros_titulo += delta;
                lo_anterior_titulo = lo;
            }
        }
    };
    avancar_logica(&mut sim, 360);
    sim.definir_joypad(0x08); // Start
    avancar_logica(&mut sim, 10);
    sim.definir_joypad(0);
    let _ = quadros_titulo;

    let mapa_codigo = resultado.mapa_codigo.clone();
    let mut por_no: BTreeMap<u16, u64> = BTreeMap::new();
    let quadro0 = quadro(&sim);
    let vblank0 = sim.ler(0xcb21);
    let ciclos0 = sim.ciclos;
    let mut por_rotina: BTreeMap<String, u64> = BTreeMap::new();
    let mut entradas: BTreeMap<u16, u64> = BTreeMap::new();
    let mut vblank_pendente: BTreeMap<u8, u64> = BTreeMap::new();
    let mut vblank_fila: BTreeMap<u8, u64> = BTreeMap::new();
    let mut vblank_em_nmi = 0u64;
    let endereco_vblank = resultado.rotulos_runtime.get("rotina_vblank").copied().unwrap_or(0);
    let mut escritores: BTreeMap<u16, u64> = BTreeMap::new();
    let mut quadro_anterior = quadro(&sim);
    let mut total: u64 = 0;
    let mut quadros_contados: u32 = 0;
    let mut lo_anterior = sim.ler(0xc81a);
    while quadros_contados < 600 {
        let pc = sim.pc;
        *entradas.entry(pc).or_default() += 1;
        if pc == endereco_vblank {
            *vblank_pendente.entry(sim.ler(0xff80)).or_default() += 1;
            *vblank_fila.entry(sim.ler(0xcb2e)).or_default() += 1;
            if sim.ler(0xcb26) != 0 { vblank_em_nmi += 1; }
        }
        let ciclos = sim.passo().unwrap() as u64;
        total += ciclos;
        let lo_agora = sim.ler(0xc81a);
        if lo_agora != lo_anterior {
            quadros_contados += lo_agora.wrapping_sub(lo_anterior) as u32;
            lo_anterior = lo_agora;
        }
        let _ = quadro_anterior;
        if pc >= 0x4000 && pc < 0x8000 {
            let banco = sim.banco_rom_atual() as u8;
            let indice = mapa_codigo.partition_point(|(b, e, _)| (*b, *e) <= (banco, pc));
            if indice > 0 && mapa_codigo[indice - 1].0 == banco {
                *por_no.entry(mapa_codigo[indice - 1].2).or_default() += ciclos;
            }
        }
        let nome = if pc < 0x4000 {
            match rotulos.binary_search_by_key(&pc, |(endereco, _)| *endereco) {
                Ok(i) => rotulos[i].1.clone(),
                Err(0) => "cabecalho/boot".to_string(),
                Err(i) => rotulos[i - 1].1.clone(),
            }
        } else if pc < 0x8000 {
            "codigo_rebaixado_jogo".to_string()
        } else {
            "fora_rom".to_string()
        };
        *por_rotina.entry(nome).or_default() += ciclos;
        if total > 400_000_000 {
            println!("TEMPO ESGOTADO");
            break;
        }
    }
    let ciclos = sim.ciclos - ciclos0;
    println!("quadro0={} vblank_total {} -> {} pendente={} em_nmi={}", quadro0, vblank0, sim.ler(0xcb21), sim.ler(0xff80), sim.ler(0xcb26));
    println!(
        "600 quadros de logica: {} ciclos T = {:.0} T/quadro = {:.2}/s (simulador)",
        ciclos,
        ciclos as f64 / 600.0,
        600.0 / (ciclos as f64 / 140_448.0 / 59.7275)
    );
    for nome in ["aplicar_video", "rotina_vblank", "verificar_interrupcao", "copiar_janela", "aplicar_oam", "copiar_hud", "decidir_hud"] {
        if let Some(endereco) = resultado.rotulos_runtime.get(nome) {
            println!("entradas {} @{:#06x}: {}", nome, endereco, entradas.get(endereco).copied().unwrap_or(0));
        }
    }
    println!("ly={} lcdc={:02x}", sim.ler(0xff44), sim.ler(0xff40));
    let mut esc: Vec<(u16, u64)> = escritores.into_iter().collect();
    esc.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (pc, n) in esc.iter().take(10) { println!("escreve QUADRO pc={:#06x} x{}", pc, n); }
    println!("vblank: pendente={vblank_pendente:?} fila={vblank_fila:?} em_nmi={vblank_em_nmi}");
    let mut nos: Vec<(u16, u64)> = por_no.into_iter().collect();
    nos.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
    println!("-- nos NES mais caros (codigo rebaixado) --");
    for (endereco, c) in nos.iter().take(40) {
        println!("{:>12} {:5.1}%  {:6.0} T/quadro  ${:04X}", c, *c as f64 / total as f64 * 100.0, *c as f64 / 600.0, endereco);
    }
    let mut ordenado: Vec<(String, u64)> = por_rotina.into_iter().collect();
    ordenado.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
    for (nome, c) in ordenado.iter().take(40) {
        println!(
            "{:>12} {:5.1}%  {:6.0} T/quadro  {}",
            c,
            *c as f64 / total as f64 * 100.0,
            *c as f64 / 600.0,
            nome
        );
    }
}
