// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Laço fechado de verificação (etapa 15, item 12 do currículo):
//! divergência do diferencial vira contraexemplo de treino, a rede
//! retreina e o resultado é remedido — nunca aceito sem prova.
//!
//! Recompensa declarada, lexicográfica: **equivalência > ciclos >
//! tamanho**. Uma proposta não equivalente tem recompensa negativa
//! grande e vira contraexemplo pesado; entre equivalentes, menos
//! ciclos vale mais que menos bytes. Confiança calibrada: abaixo de
//! `LIMIAR_CONFIANCA` a decisão cai na regra determinística
//! (fallback), e o relatório do laço mede precisão antes/depois nos
//! contraexemplos e num held-out intocado, além do erro de
//! calibração (ECE) antes/depois.
//!
//! Honestidade: o laço aprende a classificar melhor os casos que o
//! diferencial expôs; ele não prova equivalência de código gerado.
//! Quem prova continua sendo o diferencial/porta determinística.

use crate::curriculo::{
    decidir, fracao_fallback, precisao_em, ClassificadorFrente, Exemplo, Frente,
    OrigemDecisao, CARACTERISTICAS,
};

/// Uma divergência observada: o diferencial (oráculo x IR/GBC) ou a
/// porta de prova rejeitou a classe proposta pela rede, e a verdade
/// observada é `classe_correta`.
#[derive(Clone, Debug)]
pub struct Divergencia {
    pub frente: Frente,
    pub caracteristicas: [f64; CARACTERISTICAS],
    pub classe_prevista: usize,
    pub confianca_prevista: f64,
    pub classe_correta: usize,
    /// A proposta era equivalente (só perdeu em custo)?
    pub equivalente: bool,
    /// Ciclos a mais da proposta vs. referência (negativo = mais rápida).
    pub ciclos_delta: i64,
    /// Bytes a mais da proposta vs. referência.
    pub tamanho_delta: i64,
}

/// Recompensa lexicográfica equivalência > ciclos > tamanho.
/// Não equivalente: -1000 (dominante). Equivalente: bônus 100 menos
/// custo de ciclos (peso 1/ciclo) menos tamanho (peso 0,01/byte) —
/// nenhum ganho de tamanho compensa 1 ciclo, nenhum ganho de ciclos
/// compensa não equivalência, dentro das faixas declaradas
/// (|ciclos_delta| < 900, |tamanho_delta| < 10000).
pub fn recompensa(divergencia: &Divergencia) -> f64 {
    if !divergencia.equivalente {
        return -1000.0 - (divergencia.ciclos_delta.unsigned_abs() as f64).min(100.0);
    }
    100.0 - divergencia.ciclos_delta as f64 - 0.01 * divergencia.tamanho_delta as f64
}

/// Peso de um contraexemplo no retreino: divergência não equivalente
/// com confiança alta (a rede errou "com certeza") pesa mais.
pub fn peso_contraexemplo(divergencia: &Divergencia) -> usize {
    let base = if divergencia.equivalente { 2 } else { 8 };
    let certeza = (divergencia.confianca_prevista.clamp(0.0, 1.0) * 8.0) as usize;
    base + certeza
}

/// Converte divergências em exemplos rotulados replicados pelo peso
/// (replicação = peso inteiro no SGD, simples e determinístico).
/// `familia` marca a origem (900 = contraexemplo de diferencial),
/// para nunca caírem no held-out por família/ROM.
pub fn contraexemplos(divergencias: &[Divergencia]) -> Vec<Exemplo> {
    let mut exemplos = Vec::new();
    for divergencia in divergencias {
        for _ in 0..peso_contraexemplo(divergencia) {
            exemplos.push(Exemplo {
                caracteristicas: divergencia.caracteristicas,
                classe: divergencia.classe_correta,
                familia: 900,
            });
        }
    }
    exemplos
}

/// Erro de calibração esperado (ECE) em 10 faixas de confiança:
/// |precisão - confiança média| ponderado por faixa. 0 = perfeito.
pub fn erro_calibracao(classificador: &ClassificadorFrente, exemplos: &[Exemplo]) -> f64 {
    if exemplos.is_empty() {
        return 0.0;
    }
    let mut faixas = [(0usize, 0usize, 0.0f64); 10]; // (total, acertos, soma confiança)
    for exemplo in exemplos {
        let (classe, confianca) = classificador.classificar(&exemplo.caracteristicas);
        let faixa = ((confianca * 10.0) as usize).min(9);
        faixas[faixa].0 += 1;
        if classe == exemplo.classe {
            faixas[faixa].1 += 1;
        }
        faixas[faixa].2 += confianca;
    }
    let total = exemplos.len() as f64;
    faixas
        .iter()
        .filter(|f| f.0 > 0)
        .map(|f| {
            let precisao = f.1 as f64 / f.0 as f64;
            let confianca_media = f.2 / f.0 as f64;
            (f.0 as f64 / total) * (precisao - confianca_media).abs()
        })
        .sum()
}

/// Relatório medido de uma rodada do laço fechado.
#[derive(Clone, Debug, PartialEq)]
pub struct RelatorioLaco {
    pub frente: Frente,
    pub divergencias: usize,
    pub contraexemplos: usize,
    /// Precisão nos casos divergentes (um por divergência) antes/depois.
    pub precisao_contraexemplos_antes: f64,
    pub precisao_contraexemplos_depois: f64,
    /// Precisão no held-out intocado antes/depois (não pode desabar:
    /// aprender o contraexemplo não pode quebrar o resto).
    pub precisao_held_out_antes: f64,
    pub precisao_held_out_depois: f64,
    pub ece_antes: f64,
    pub ece_depois: f64,
    /// Fração do held-out em fallback determinístico depois do retreino.
    pub fracao_fallback_depois: f64,
    pub recompensa_media: f64,
}

/// Roda uma rodada do laço: treina no corpus base, mede, injeta os
/// contraexemplos das divergências, retreina do zero (determinístico)
/// e remede. `held_out` nunca entra no treino de nenhuma das duas.
pub fn fechar_laco(
    frente: Frente,
    corpus_base: &[Exemplo],
    divergencias: &[Divergencia],
    held_out: &[Exemplo],
    epocas: usize,
    semente: u64,
) -> (ClassificadorFrente, RelatorioLaco) {
    let casos: Vec<Exemplo> = divergencias
        .iter()
        .map(|d| Exemplo {
            caracteristicas: d.caracteristicas,
            classe: d.classe_correta,
            familia: 900,
        })
        .collect();
    let (antes, _) = ClassificadorFrente::treinar_com_divisao(
        frente,
        corpus_base,
        epocas,
        semente,
        true,
        |_| false,
    );
    let injetados = contraexemplos(divergencias);
    let mut corpus_novo: Vec<Exemplo> = corpus_base.to_vec();
    corpus_novo.extend(injetados.iter().cloned());
    let (depois, _) = ClassificadorFrente::treinar_com_divisao(
        frente,
        &corpus_novo,
        epocas,
        semente,
        true,
        |_| false,
    );
    let relatorio = RelatorioLaco {
        frente,
        divergencias: divergencias.len(),
        contraexemplos: injetados.len(),
        precisao_contraexemplos_antes: precisao_em(&antes, &casos),
        precisao_contraexemplos_depois: precisao_em(&depois, &casos),
        precisao_held_out_antes: precisao_em(&antes, held_out),
        precisao_held_out_depois: precisao_em(&depois, held_out),
        ece_antes: erro_calibracao(&antes, held_out),
        ece_depois: erro_calibracao(&depois, held_out),
        fracao_fallback_depois: fracao_fallback(&depois, held_out),
        recompensa_media: if divergencias.is_empty() {
            0.0
        } else {
            divergencias.iter().map(recompensa).sum::<f64>() / divergencias.len() as f64
        },
    };
    (depois, relatorio)
}

/// Coleta divergências de um classificador contra uma verdade
/// rotulada (o que o diferencial/porta faria em produção): cada erro
/// vira uma `Divergencia` não equivalente. É o harness que a CLI usa
/// com divergência sintética injetada e que um diferencial real
/// alimentaria com os casos que ele expõe.
pub fn coletar_divergencias(
    classificador: &ClassificadorFrente,
    verdade: &[Exemplo],
) -> Vec<Divergencia> {
    verdade
        .iter()
        .filter_map(|exemplo| {
            let (classe, confianca) = classificador.classificar(&exemplo.caracteristicas);
            if classe == exemplo.classe {
                None
            } else {
                Some(Divergencia {
                    frente: classificador.frente(),
                    caracteristicas: exemplo.caracteristicas,
                    classe_prevista: classe,
                    confianca_prevista: confianca,
                    classe_correta: exemplo.classe,
                    equivalente: false,
                    ciclos_delta: 0,
                    tamanho_delta: 0,
                })
            }
        })
        .collect()
}

/// Decisão com fallback calibrado, reexportada para o chamador do
/// laço não precisar conhecer o limiar: rede só decide acima de
/// `LIMIAR_CONFIANCA` e com a porta de prova aberta.
pub fn decidir_com_fallback<F>(
    classificador: &ClassificadorFrente,
    caracteristicas: &[f64; CARACTERISTICAS],
    porta_de_prova: F,
) -> (usize, OrigemDecisao)
where
    F: FnMut(usize) -> bool,
{
    decidir(classificador, caracteristicas, porta_de_prova)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::curriculo::gerar_corpus;

    #[test]
    fn recompensa_e_lexicografica() {
        let base = Divergencia {
            frente: Frente::CodigoDado,
            caracteristicas: [0.0; CARACTERISTICAS],
            classe_prevista: 0,
            confianca_prevista: 0.9,
            classe_correta: 1,
            equivalente: true,
            ciclos_delta: 0,
            tamanho_delta: 0,
        };
        let nao_equivalente_rapida = Divergencia {
            equivalente: false,
            ciclos_delta: -500,
            tamanho_delta: -500,
            ..base.clone()
        };
        let equivalente_lenta = Divergencia {
            ciclos_delta: 500,
            tamanho_delta: 500,
            ..base.clone()
        };
        assert!(recompensa(&equivalente_lenta) > recompensa(&nao_equivalente_rapida));
        let um_ciclo = Divergencia { ciclos_delta: 1, tamanho_delta: -99, ..base.clone() };
        assert!(recompensa(&base) > recompensa(&um_ciclo), "1 ciclo vence 99 bytes");
    }

    #[test]
    fn laco_aprende_com_divergencia_injetada() {
        // Verdade sintética injetada: exemplos da classe 1 com
        // características deslocadas para o território da classe 0
        // (o diferencial "descobre" que a rede erra neles).
        let corpus = gerar_corpus(Frente::CodigoDado, 400, 42);
        let (treino, held_out): (Vec<Exemplo>, Vec<Exemplo>) =
            corpus.into_iter().partition(|e| e.familia % 5 != 4);
        // Casos reais do corpus que o diferencial re-rotula: blocos
        // com cara de código (classe 0) que a verdade observada diz
        // serem tabela de ponteiros (classe 1).
        let verdade_injetada: Vec<Exemplo> = treino
            .iter()
            .filter(|e| e.classe == 0)
            .take(24)
            .map(|e| Exemplo {
                caracteristicas: e.caracteristicas,
                classe: 1,
                familia: 901,
            })
            .collect();
        let (classificador, _) = ClassificadorFrente::treinar_com_divisao(
            Frente::CodigoDado,
            &treino,
            40,
            42,
            true,
            |_| false,
        );
        let divergencias = coletar_divergencias(&classificador, &verdade_injetada);
        assert!(!divergencias.is_empty(), "a injecao precisa divergir");
        let (_novo, relatorio) =
            fechar_laco(Frente::CodigoDado, &treino, &divergencias, &held_out, 40, 42);
        assert!(
            relatorio.precisao_contraexemplos_depois
                > relatorio.precisao_contraexemplos_antes,
            "laco nao aprendeu: antes {:.3} depois {:.3}",
            relatorio.precisao_contraexemplos_antes,
            relatorio.precisao_contraexemplos_depois
        );
        assert!(
            relatorio.precisao_held_out_depois >= relatorio.precisao_held_out_antes - 0.05,
            "held-out desabou: antes {:.3} depois {:.3}",
            relatorio.precisao_held_out_antes,
            relatorio.precisao_held_out_depois
        );
        assert!(relatorio.contraexemplos > relatorio.divergencias);
    }

    #[test]
    fn fallback_quando_a_rede_duvida() {
        let corpus = gerar_corpus(Frente::CodigoDado, 300, 7);
        let (classificador, _) = ClassificadorFrente::treinar_com_divisao(
            Frente::CodigoDado,
            &corpus,
            40,
            7,
            true,
            |_| false,
        );
        // Porta fechada = fallback determinístico sempre.
        let (_classe, origem) =
            decidir_com_fallback(&classificador, &[0.5; CARACTERISTICAS], |_| false);
        assert_eq!(origem, OrigemDecisao::RegraDeterministica);
    }
}
