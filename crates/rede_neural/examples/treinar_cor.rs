// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Treino medido da rede de cor (etapa 13): corpus completo,
//! held-out contra a conversão determinística e o ótimo da busca,
//! e a porta de prova sobre as tabelas viva-lcd e fiel.
//!
//! Uso: cargo run --release -p rede_neural --example treinar_cor

use std::time::Instant;

use rede_neural::cor::{aplicar_porta, gerar_corpus_cor, PoliticaCor, RedeCor};

fn main() {
    let inicio = Instant::now();
    let corpus = gerar_corpus_cor();
    println!("corpus: {} amostras em {:?}", corpus.len(), inicio.elapsed());
    let inicio = Instant::now();
    let epocas: usize = std::env::args().nth(1).and_then(|t| t.parse().ok()).unwrap_or(300);
    let (rede, relatorio) = RedeCor::treinar(&corpus, epocas, 13);
    println!("treino: {} amostras, held-out {}, {} epocas em {:?}",
        relatorio.treino, relatorio.held_out, relatorio.epocas, inicio.elapsed());
    println!("held-out dE medio: rede {:.3} | deterministica {:.3} | otimo da busca {:.3}",
        relatorio.erro_rede_held_out,
        relatorio.erro_deterministico_held_out,
        relatorio.erro_otimo_held_out);
    println!("held-out: rede vence a deterministica em {:.1}% das amostras",
        relatorio.fracao_vitorias_held_out * 100.0);
    for politica in [PoliticaCor::VivaLcd, PoliticaCor::Fiel] {
        let (_tabela, porta) = aplicar_porta(&rede, politica);
        println!("porta {}: {} de 64 sugestoes aceitas; dE medio {:.3} -> {:.3}",
            politica.nome(), porta.aceitas, porta.erro_medio_antes, porta.erro_medio_depois);
    }
}
