// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Diagnóstico da detecção de apresentação (etapa 12):
//! `analisar_apresentacao <rom.nes> [quadros]`.

use semantica::apresentacao::{analisar, coletar_amostras, diferencial_apresentacao};

fn main() {
    let argumentos: Vec<String> = std::env::args().collect();
    let caminho = argumentos.get(1).expect("uso: analisar_apresentacao <rom.nes> [quadros]");
    let quadros: u64 = argumentos.get(2).and_then(|q| q.parse().ok()).unwrap_or(2400);
    let bytes = std::fs::read(caminho).expect("ler ROM");
    let rom = ines::analisar(&bytes).expect("ROM iNES valida");
    let resolvido = perfil::resolver_automatico(&rom);
    println!("{}", resolvido.relatorio());
    let amostras = coletar_amostras(&rom, &resolvido, quadros).expect("coletar amostras");
    let hits = amostras.iter().filter(|a| a.eventos.iter().any(|e| matches!(e, semantica::apresentacao::EventoApresentacao::HitSprite0 { .. }))).count();
    let rolagens = amostras.iter().filter(|a| a.eventos.iter().any(|e| matches!(e, semantica::apresentacao::EventoApresentacao::EscritaPpu { registrador: 5 | 6, scanline, .. } if *scanline < 240))).count();
    println!("eventos: amostras com hit sprite0 {hits}, com escrita de rolagem visivel {rolagens}");
    if let Some(amostra) = amostras.iter().find(|a| a.numero == 1500) {
        println!("quadro 1500 controle ${:02x} mascara ${:02x} renderizou {} eventos {:?}", amostra.controle, amostra.mascara, amostra.renderizou, amostra.eventos.iter().filter(|e| matches!(e, semantica::apresentacao::EventoApresentacao::HitSprite0 { .. } | semantica::apresentacao::EventoApresentacao::EscritaPpu { registrador: 0 | 1 | 5 | 6, .. })).collect::<Vec<_>>());
    }
    let analise = analisar(&amostras, &resolvido.perfil);
    print!("{}", analise.relatorio());
    for candidato in &analise.candidatos {
        let diferencial = diferencial_apresentacao(&amostras, candidato);
        println!(
            "diferencial {} linhas {}-{}: {} amostras, {} campos, {} divergencias, cobertura minima {:.0}%",
            candidato.tipo.nome(),
            candidato.linha_inicio,
            candidato.linha_inicio + candidato.altura - 1,
            diferencial.amostras_comparadas,
            diferencial.campos_comparados,
            diferencial.divergencias,
            diferencial.cobertura_minima * 100.0
        );
    }
}
