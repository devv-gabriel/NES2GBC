// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Medição da etapa 10 (perfeição da ROM): variantes de perfil
// (teto da fila de NMI) na carga fixa reproduzível — título até 360
// quadros de lógica, Start por 10, partida de 600 quadros de lógica
// — no simulador SM83 interno, com distribuição de lógica por
// VBlank, espera no nó $F291 e intervalos entre entregas.
//
// Uso: medir_etapa10 <rom.nes> [teto1,teto2,...]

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

fn medir(rom_gbc: Vec<u8>, mapa: &[(u8, u16, u16)], rotulo: &str) {
    let (banco_espera, endereco_espera) = mapa
        .iter()
        .find(|(_, _, nes)| *nes == 0xf291)
        .map(|(b, e, _)| (*b, *e))
        .unwrap_or((0, 0));

    // Título: 360 quadros de lógica, contando VBlanks (0xCB21).
    let mut sim = sm83::Simulador::novo(rom_gbc);
    let v0 = sim.ler(0xcb21) as u32;
    let c0 = sim.ciclos;
    avancar_logica(&mut sim, 360);
    let v_titulo = (sim.ler(0xcb21) as u32).wrapping_sub(v0) & 0xff;
    let t_titulo = sim.ciclos - c0;
    println!(
        "[{rotulo}] titulo: 360 logica em {v_titulo} VBlanks, {:.0} T/quadro = {:.2}/s",
        t_titulo as f64 / 360.0,
        360.0 / (t_titulo as f64 / 140_448.0 / 59.7275)
    );

    sim.definir_joypad(0x08);
    avancar_logica(&mut sim, 10);
    sim.definir_joypad(0);

    // Partida: 600 quadros de lógica.
    let ciclos0 = sim.ciclos;
    let mut ultimo = sim.ciclos;
    let mut contados = 0u32;
    let mut espera = 0u64;
    let mut intervalos: Vec<u64> = Vec::new();
    let mut distribuicao: BTreeMap<u32, u32> = BTreeMap::new();
    let mut logica_no_vblank = 0u32;
    let mut vblank_anterior = sim.ler(0xcb21);
    let mut anterior = sim.ler(0xc81a);
    while contados < 600 {
        let pc = sim.pc;
        let na_espera = banco_espera != 0
            && pc >= endereco_espera
            && pc < endereco_espera + 64
            && sim.banco_rom_atual() as u8 == banco_espera
            && {
                let i = mapa.partition_point(|(b, e, _)| (*b, *e) <= (banco_espera, pc));
                i > 0 && mapa[i - 1].2 == 0xf291
            };
        let ciclos = sim.passo().expect("simulador SM83 parou") as u64;
        if na_espera {
            espera += ciclos;
        }
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            let delta = atual.wrapping_sub(anterior) as u32;
            contados += delta;
            logica_no_vblank += delta;
            anterior = atual;
            intervalos.push(sim.ciclos - ultimo);
            ultimo = sim.ciclos;
        }
        let v = sim.ler(0xcb21);
        if v != vblank_anterior {
            // Pode ter passado mais de um VBlank num passo longo (GDMA).
            let dv = v.wrapping_sub(vblank_anterior) as u32;
            *distribuicao.entry(logica_no_vblank).or_default() += 1;
            for _ in 1..dv {
                *distribuicao.entry(0).or_default() += 1;
            }
            logica_no_vblank = 0;
            vblank_anterior = v;
        }
    }
    let total = sim.ciclos - ciclos0;
    let vblanks: u32 = distribuicao.values().sum();
    let repetidas = distribuicao.get(&0).copied().unwrap_or(0);
    intervalos.sort_unstable();
    let n = intervalos.len();
    println!(
        "[{rotulo}] partida: 600 logica em {vblanks} VBlanks = {:.2}/s; {:.0} T/quadro; espera {:.0} T/quadro; trabalho {:.0} T/quadro",
        600.0 / (total as f64 / 140_448.0 / 59.7275),
        total as f64 / 600.0,
        espera as f64 / 600.0,
        (total - espera) as f64 / 600.0
    );
    println!(
        "[{rotulo}] distribuicao logica/VBlank {distribuicao:?}; repetidas {repetidas}/{vblanks} = {:.1}%",
        repetidas as f64 / vblanks as f64 * 100.0
    );
    println!(
        "[{rotulo}] intervalos T: min {} p25 {} mediana {} p75 {} p95 {} max {}; acima do periodo {}/{n}",
        intervalos[0],
        intervalos[n / 4],
        intervalos[n / 2],
        intervalos[3 * n / 4],
        intervalos[19 * n / 20],
        intervalos[n - 1],
        intervalos.iter().filter(|&&i| i > 140_448).count()
    );
}

fn main() {
    let caminho = std::env::args().nth(1).expect("uso: medir_etapa10 <rom.nes> [tetos]");
    let bytes = std::fs::read(&caminho).unwrap();
    let rom = ines::analisar(&bytes).unwrap();
    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();

    // Variantes: "fila" ou "fila:ticks" separadas por virgula.
    let variantes: Vec<(u8, u8)> = std::env::args()
        .nth(2)
        .map(|s| {
            s.split(',')
                .filter_map(|t| {
                    let mut partes = t.trim().split(':');
                    let fila: u8 = partes.next()?.parse().ok()?;
                    let ticks: u8 = partes.next().and_then(|v| v.parse().ok()).unwrap_or(3);
                    Some((fila, ticks))
                })
                .collect()
        })
        .unwrap_or_else(|| vec![(32, 3)]);
    for (teto, ticks) in variantes {
        let mut resolvido = perfil::resolver_automatico(&rom);
        resolvido.perfil.teto_fila_nmi = teto;
        resolvido.perfil.teto_ticks_audio = ticks;
        let resultado =
            gerar::gerar_semantico_com_perfil(&rom, &programa, Some((&trace, 1800)), &resolvido)
                .unwrap();
        medir(
            resultado.rom_gbc.clone(),
            &resultado.mapa_codigo.clone(),
            &format!("teto={teto} ticks={ticks}"),
        );
    }
}
