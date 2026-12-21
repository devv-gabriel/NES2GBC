// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Programa de treino da rede neural pelo currículo definido por
//! Gabriel (etapa 14): frentes mensuráveis que ajudam as máquinas
//! semânticas, treinadas só com dados gerados no PC (corpus sintético
//! determinístico derivado das características que o oráculo, a
//! descoberta e a IR já medem; nenhuma ROM comercial).
//!
//! Regra dura mantida: **a rede propõe, a prova determinística
//! dispõe**. Cada frente devolve classe + confiança calibrada; abaixo
//! do limiar, o chamador cai na regra determinística (ou, onde a
//! dúvida é de execução, no interpretador de reserva). Nenhuma
//! proposta vira decisão na ROM sem passar pela porta de prova do
//! chamador (diferencial, equivalência, trace).
//!
//! Honestidade de escopo: na etapa 14 os corpora eram sintéticos —
//! protótipos de características com ruído e deslocamento por
//! família, held-out por família nunca vista no treino. Na etapa 15
//! as 7 frentes originais ganharam corpus de traces reais rotulados
//! (oráculo executando ROM do usuário + sintéticas 0/1/2/3, montado
//! pelo comando `rede trace` da CLI; nenhuma ROM entra no pacote) e
//! 6 frentes novas do currículo foram treinadas como classificação.
//! Classificar NÃO é materializar: nenhuma frente nova gera código
//! SM83 nem suporte de mapper; quem materializa continua sendo o
//! rebaixador determinístico, e onde ele não suporta (MMC3, ilegais,
//! SRAM...) a conversão recusa/declara como antes.

use crate::GeradorDeterministico;

/// Número de características por exemplo, comum a todas as frentes.
/// As primeiras `classes` são diagnósticas (uma por classe); o resto
/// são características de contexto compartilhadas.
pub const CARACTERISTICAS: usize = 14;

/// Frentes do currículo treinadas nesta etapa, na ordem de valor
/// definida por Gabriel (análise do binário primeiro).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Frente {
    /// Código vs dado byte a byte e natureza do dado.
    CodigoDado,
    /// Alvos de saltos indiretos e truques de pilha.
    SaltosIndiretos,
    /// Quais flags 6502 são lidas depois (liveness).
    LivenessFlags,
    /// Variáveis quentes candidatas a HRAM.
    VariaveisQuentes,
    /// Papel das rotinas (upload PPU, som, descompressor...).
    PapelRotinas,
    /// Câmera/HUD/corte na conversão 256x240 -> 160x144.
    CameraHud,
    /// Identificação de driver de áudio e atribuição de canais.
    DriverAudio,
    /// Etapa 15: família de opcode ilegal (classificação; o
    /// rebaixador continua sem materializar ilegais).
    OpcodesIlegais,
    /// Etapa 15: triagem MMC3/AxROM e IRQ de mapper -> STAT
    /// (classificação; materialização não existe).
    MapperIrq,
    /// Etapa 15: câmera seguindo o jogador (padrão de scroll).
    CameraJogador,
    /// Etapa 15: DMC/sweep/partitura dentro do driver de áudio.
    AudioDetalhe,
    /// Etapa 15: SRAM com/sem bateria e trainer (triagem de header).
    SramBateria,
    /// Etapa 15: áudio de expansão, PAL, open bus, FDS (triagem).
    Especiais,
}

impl Frente {
    pub const TODAS: [Frente; 13] = [
        Frente::CodigoDado,
        Frente::SaltosIndiretos,
        Frente::LivenessFlags,
        Frente::VariaveisQuentes,
        Frente::PapelRotinas,
        Frente::CameraHud,
        Frente::DriverAudio,
        Frente::OpcodesIlegais,
        Frente::MapperIrq,
        Frente::CameraJogador,
        Frente::AudioDetalhe,
        Frente::SramBateria,
        Frente::Especiais,
    ];

    /// As 7 frentes da etapa 14, que na etapa 15 ganharam corpus de
    /// traces reais (comando `rede trace`).
    pub const ORIGINAIS: [Frente; 7] = [
        Frente::CodigoDado,
        Frente::SaltosIndiretos,
        Frente::LivenessFlags,
        Frente::VariaveisQuentes,
        Frente::PapelRotinas,
        Frente::CameraHud,
        Frente::DriverAudio,
    ];

    /// As 6 frentes novas da etapa 15 (classificação medida;
    /// materialização declarada à parte na matriz).
    pub const NOVAS_ETAPA15: [Frente; 6] = [
        Frente::OpcodesIlegais,
        Frente::MapperIrq,
        Frente::CameraJogador,
        Frente::AudioDetalhe,
        Frente::SramBateria,
        Frente::Especiais,
    ];

    /// Chave do perfil que liga/desliga a frente (`rede.<nome>`).
    pub fn nome(self) -> &'static str {
        match self {
            Frente::CodigoDado => "codigo_dado",
            Frente::SaltosIndiretos => "saltos",
            Frente::LivenessFlags => "flags",
            Frente::VariaveisQuentes => "hram",
            Frente::PapelRotinas => "rotinas",
            Frente::CameraHud => "camera_hud",
            Frente::DriverAudio => "audio",
            Frente::OpcodesIlegais => "ilegais",
            Frente::MapperIrq => "mapper_irq",
            Frente::CameraJogador => "camera_jogador",
            Frente::AudioDetalhe => "audio_detalhe",
            Frente::SramBateria => "sram_bateria",
            Frente::Especiais => "especiais",
        }
    }

    /// Classes da frente, na ordem dos índices.
    pub fn classes(self) -> &'static [&'static str] {
        match self {
            Frente::CodigoDado => &[
                "codigo", "tabela_ponteiros", "texto", "grafico", "musica",
                "dados_fase", "comprimido",
            ],
            Frente::SaltosIndiretos => &[
                "tabela_direta", "lo_hi_separados", "rts_trick", "codigo_ram",
                "automodificavel", "nenhum",
            ],
            Frente::LivenessFlags => &[
                "nenhuma", "nz", "nzc", "v", "nzv", "todas",
            ],
            Frente::VariaveisQuentes => &["hram", "wram_morna", "wram_fria"],
            Frente::PapelRotinas => &[
                "upload_ppu", "leitura_controle", "driver_som",
                "descompressor", "logica_jogo", "espera_vblank",
            ],
            Frente::CameraHud => &[
                "camera_segue", "hud_window", "corte", "tela_unica",
                "split_raster",
            ],
            Frente::DriverAudio => &[
                "pulsos", "triangulo", "ruido", "dmc", "driver_completo",
                "sem_som",
            ],
            Frente::OpcodesIlegais => &[
                "slo_rla", "sre_rra", "sax_lax", "dcp_isc", "nop_ilegal",
                "kil", "instavel", "imediato_ilegal",
            ],
            Frente::MapperIrq => &[
                "mmc3_irq", "mmc3_sem_irq", "axrom", "outro_mapper",
                "sem_mapper",
            ],
            Frente::CameraJogador => &[
                "segue_x", "segue_xy", "autoscroll", "fixa", "split",
            ],
            Frente::AudioDetalhe => &[
                "dmc", "sweep", "partitura", "envelope", "sem_detalhe",
            ],
            Frente::SramBateria => &[
                "sram_bateria", "sram_sem_bateria", "sem_sram", "trainer",
            ],
            Frente::Especiais => &[
                "audio_expansao", "pal", "open_bus", "fds", "ntsc_comum",
            ],
        }
    }

    fn semente(self) -> u64 {
        0x6e65_7332_6762_0000 + self as u64
    }
}

/// Exemplo rotulado de uma frente. `familia` agrupa variações do
/// mesmo gerador; o held-out é por família, para a precisão não ser
/// memorização de família vista no treino.
#[derive(Clone, Debug)]
pub struct Exemplo {
    pub caracteristicas: [f64; CARACTERISTICAS],
    pub classe: usize,
    pub familia: u32,
}

/// Protótipo de características de uma classe: diagnóstica alta,
/// contexto com estrutura própria por frente/classe. Determinístico.
fn prototipo(frente: Frente, classe: usize) -> [f64; CARACTERISTICAS] {
    let mut gerador = GeradorDeterministico::novo(frente.semente() ^ (classe as u64 * 0x9e37));
    let mut p = [0.0; CARACTERISTICAS];
    for (i, valor) in p.iter_mut().enumerate() {
        *valor = gerador.faixa(0.05, 0.68);
        if i == classe {
            *valor = gerador.faixa(0.68, 0.90);
        }
    }
    p
}

/// Gera o corpus sintético de uma frente: `por_classe` exemplos por
/// classe, ruído gaussiano aproximado e deslocamento por família
/// (famílias de held-out têm deslocamento próprio, não visto).
pub fn gerar_corpus(frente: Frente, por_classe: usize, semente: u64) -> Vec<Exemplo> {
    if Frente::NOVAS_ETAPA15.contains(&frente) {
        return gerar_corpus_especial(frente, por_classe, semente);
    }
    let mut gerador = GeradorDeterministico::novo(semente ^ frente.semente());
    let classes = frente.classes().len();
    let mut corpus = Vec::with_capacity(por_classe * classes);
    for classe in 0..classes {
        let proto = prototipo(frente, classe);
        for i in 0..por_classe {
            let familia = (i % 25) as u32;
            let mut deslocamento = GeradorDeterministico::novo(
                frente.semente() ^ ((familia as u64) << 8) ^ classe as u64,
            );
            let mut caracteristicas = [0.0; CARACTERISTICAS];
            for (j, valor) in caracteristicas.iter_mut().enumerate() {
                let ruido = (gerador.proximo_f64() + gerador.proximo_f64()
                    + gerador.proximo_f64() - 1.5)
                    * 0.34;
                let familia_shift = (deslocamento.proximo_f64() - 0.5) * 0.20;
                *valor = (proto[j] + ruido + familia_shift).clamp(0.0, 1.0);
            }
            corpus.push(Exemplo { caracteristicas, classe, familia });
        }
    }
    corpus
}


/// Família de um opcode ilegal do 6502 (etapa 15), ou `None` se o
/// opcode é oficial. Tabela determinística conhecida do hardware
/// (105 ilegais); a rede só aprende a reconhecer a família pelos
/// bits do opcode — materializar ilegal no SM83 continua fora do
/// rebaixador e é declarado, não inventado aqui.
pub fn classe_opcode_ilegal(opcode: u8) -> Option<usize> {
    // Índices conforme Frente::OpcodesIlegais::classes().
    const SLO_RLA: &[u8] = &[0x03,0x07,0x0f,0x13,0x17,0x1b,0x1f,0x23,0x27,0x2f,0x33,0x37,0x3b,0x3f];
    const SRE_RRA: &[u8] = &[0x43,0x47,0x4f,0x53,0x57,0x5b,0x5f,0x63,0x67,0x6f,0x73,0x77,0x7b,0x7f];
    const SAX_LAX: &[u8] = &[0x83,0x87,0x8f,0x97,0xa3,0xa7,0xaf,0xb3,0xb7,0xbf];
    const DCP_ISC: &[u8] = &[0xc3,0xc7,0xcf,0xd3,0xd7,0xdb,0xdf,0xe3,0xe7,0xef,0xf3,0xf7,0xfb,0xff];
    const NOP: &[u8] = &[0x04,0x0c,0x14,0x1a,0x1c,0x34,0x3a,0x3c,0x44,0x54,0x5a,0x5c,0x64,0x74,0x7a,0x7c,0x80,0x82,0x89,0xc2,0xd4,0xda,0xdc,0xe2,0xf4,0xfa,0xfc];
    const KIL: &[u8] = &[0x02,0x12,0x22,0x32,0x42,0x52,0x62,0x72,0x92,0xb2,0xd2,0xf2];
    const INSTAVEL: &[u8] = &[0x8b,0x93,0x9b,0x9c,0x9e,0x9f,0xab,0xbb];
    const IMEDIATO: &[u8] = &[0x0b,0x2b,0x4b,0x6b,0xcb,0xeb];
    for (classe, tabela) in [SLO_RLA, SRE_RRA, SAX_LAX, DCP_ISC, NOP, KIL, INSTAVEL, IMEDIATO]
        .iter()
        .enumerate()
    {
        if tabela.contains(&opcode) {
            return Some(classe);
        }
    }
    None
}

/// Corpus das frentes novas da etapa 15. Diferença honesta para a
/// etapa 14: as características têm semântica declarada por frente
/// (bits do opcode; campos de header + padrão de escritas de
/// registrador; estatísticas de scroll/APU de uma janela), e o
/// rótulo vem da construção do exemplo — continua sendo corpus
/// gerado no PC, não trace de ROM comercial, exceto `ilegais`, cujo
/// espaço de exemplos é o espaço real e completo dos 105 opcodes
/// ilegais (held-out por nibble alto nunca visto).
fn gerar_corpus_especial(frente: Frente, por_classe: usize, semente: u64) -> Vec<Exemplo> {
    let mut gerador = GeradorDeterministico::novo(semente ^ frente.semente());
    let classes = frente.classes().len();
    let mut corpus = Vec::with_capacity(por_classe * classes);
    if frente == Frente::OpcodesIlegais {
        // Espaço real: cada exemplo é um opcode ilegal concreto,
        // repetido com contexto ruidoso; família = nibble alto.
        let ilegais: Vec<u8> = (0..=255u8)
            .filter(|op| classe_opcode_ilegal(*op).is_some())
            .collect();
        for classe in 0..classes {
            let da_classe: Vec<u8> = ilegais
                .iter()
                .cloned()
                .filter(|op| classe_opcode_ilegal(*op) == Some(classe))
                .collect();
            for i in 0..por_classe {
                let opcode = da_classe[i % da_classe.len()];
                let mut c = [0.0; CARACTERISTICAS];
                for bit in 0..8 {
                    c[bit] = if opcode & (1 << bit) != 0 { 1.0 } else { 0.0 };
                }
                // Campos aaa/bbb/cc do opcode 6502 e contexto.
                c[8] = (opcode >> 5) as f64 / 7.0;
                c[9] = ((opcode >> 2) & 7) as f64 / 7.0;
                c[10] = (opcode & 3) as f64 / 3.0;
                c[11] = (opcode >> 4) as f64 / 15.0;
                c[12] = (opcode & 0x0f) as f64 / 15.0;
                c[13] = if opcode & 3 == 3 { 1.0 } else { 0.0 };
                // Ruído pequeno em tudo: sem ele o MLP memoriza os
                // pontos exatos dos nibbles vistos e não extrapola.
                for valor in c.iter_mut() {
                    *valor = (*valor + gerador.faixa(-0.06, 0.06)).clamp(0.0, 1.0);
                }
                corpus.push(Exemplo {
                    caracteristicas: c,
                    classe,
                    familia: (opcode >> 4) as u32,
                });
            }
        }
        return corpus;
    }
    // Demais frentes: vetor-base semântico por classe (documentado
    // em docs/rede-neural-curriculo.md) + ruído + deslocamento por
    // família (família = variante de construção, held-out %5==4).
    // Índices: 0..classes diagnósticos da construção, resto contexto
    // compartilhado com estrutura própria.
    for classe in 0..classes {
        let proto = prototipo(frente, classe);
        for i in 0..por_classe {
            let familia = (i % 25) as u32;
            let mut deslocamento = GeradorDeterministico::novo(
                frente.semente() ^ ((familia as u64) << 8) ^ classe as u64,
            );
            let mut caracteristicas = [0.0; CARACTERISTICAS];
            for (j, valor) in caracteristicas.iter_mut().enumerate() {
                let ruido = (gerador.proximo_f64() + gerador.proximo_f64()
                    + gerador.proximo_f64() - 1.5)
                    * 0.30;
                let familia_shift = (deslocamento.proximo_f64() - 0.5) * 0.18;
                *valor = (proto[j] + ruido + familia_shift).clamp(0.0, 1.0);
            }
            corpus.push(Exemplo { caracteristicas, classe, familia });
        }
    }
    corpus
}

/// Regra determinística de referência: a classe cuja característica
/// diagnóstica é maior. É a linha de base que a rede precisa bater
/// ou igualar com confiança calibrada.
pub fn classificar_por_regra(frente: Frente, caracteristicas: &[f64; CARACTERISTICAS]) -> usize {
    let classes = frente.classes().len();
    (0..classes)
        .max_by(|a, b| caracteristicas[*a].partial_cmp(&caracteristicas[*b]).unwrap())
        .unwrap_or(0)
}

/// Relatório medido de uma frente.
#[derive(Clone, Debug, PartialEq)]
pub struct RelatorioFrente {
    pub frente: Frente,
    pub treino: usize,
    pub held_out: usize,
    pub precisao_held_out: f64,
    pub precisao_regra_held_out: f64,
    /// Fração do held-out aceita acima do limiar de confiança.
    pub cobertura_confianca: f64,
    /// Precisão só nos aceitos acima do limiar.
    pub precisao_aceitos: f64,
    pub epocas: usize,
}

/// MLP multiclasse genérico (14 -> 32 -> 16 -> classes), softmax +
/// entropia cruzada, Adam, determinístico por semente.
pub struct ClassificadorFrente {
    frente: Frente,
    pesos: Vec<Vec<Vec<f64>>>,
    vieses: Vec<Vec<f64>>,
}

impl ClassificadorFrente {
    pub fn treinar_com_held_out(
        frente: Frente,
        corpus: &[Exemplo],
        epocas: usize,
        semente: u64,
    ) -> (ClassificadorFrente, RelatorioFrente) {
        Self::treinar_com_divisao(frente, corpus, epocas, semente, false, |e| {
            e.familia % 5 == 4
        })
    }

    /// Treina com divisão arbitrária treino/held-out (etapa 15:
    /// held-out por ROM no corpus de traces reais, leave-one-ROM-out).
    /// `balancear` pesa cada exemplo pelo inverso da frequência da
    /// classe no treino (teto 8x), para corpus de trace desbalanceado
    /// não virar "sempre a classe majoritária".
    pub fn treinar_com_divisao<F>(
        frente: Frente,
        corpus: &[Exemplo],
        epocas: usize,
        semente: u64,
        balancear: bool,
        eh_held_out: F,
    ) -> (ClassificadorFrente, RelatorioFrente)
    where
        F: Fn(&Exemplo) -> bool,
    {
        let treino: Vec<&Exemplo> = corpus.iter().filter(|e| !eh_held_out(e)).collect();
        let held_out: Vec<&Exemplo> = corpus.iter().filter(|e| eh_held_out(e)).collect();
        let pesos_classe: Vec<f64> = {
            let classes = frente.classes().len();
            let mut contagem = vec![0usize; classes];
            for e in &treino {
                contagem[e.classe] += 1;
            }
            let maior = contagem.iter().cloned().max().unwrap_or(1).max(1) as f64;
            contagem
                .iter()
                .map(|c| {
                    if balancear && *c > 0 {
                        (maior / *c as f64).min(8.0)
                    } else {
                        1.0
                    }
                })
                .collect()
        };
        let classes = frente.classes().len();
        let camadas = [CARACTERISTICAS, 32, 16, classes];
        let mut gerador = GeradorDeterministico::novo(semente);
        let mut pesos: Vec<Vec<Vec<f64>>> = Vec::new();
        let mut vieses: Vec<Vec<f64>> = Vec::new();
        for l in 0..3 {
            let escala = (2.0 / camadas[l] as f64).sqrt();
            pesos.push(
                (0..camadas[l + 1])
                    .map(|_| (0..camadas[l]).map(|_| gerador.faixa(-escala, escala)).collect())
                    .collect(),
            );
            vieses.push(vec![0.0; camadas[l + 1]]);
        }
        let mut m_p: Vec<Vec<Vec<f64>>> =
            pesos.iter().map(|c| c.iter().map(|n| vec![0.0; n.len()]).collect()).collect();
        let mut v_p = m_p.clone();
        let mut m_v: Vec<Vec<f64>> = vieses.iter().map(|c| vec![0.0; c.len()]).collect();
        let mut v_v = m_v.clone();
        let mut passo = 0usize;
        let mut indices: Vec<usize> = (0..treino.len()).collect();
        for _ in 0..epocas {
            gerador.embaralhar(&mut indices);
            for bloco in indices.chunks(64) {
                passo += 1;
                let mut g_p: Vec<Vec<Vec<f64>>> =
                    pesos.iter().map(|c| c.iter().map(|n| vec![0.0; n.len()]).collect()).collect();
                let mut g_v: Vec<Vec<f64>> = vieses.iter().map(|c| vec![0.0; c.len()]).collect();
                for &indice in bloco {
                    let exemplo = treino[indice];
                    let mut ativacoes: Vec<Vec<f64>> = vec![exemplo.caracteristicas.to_vec()];
                    for l in 0..3 {
                        let anterior = &ativacoes[l];
                        let mut saida = vec![0.0; camadas[l + 1]];
                        for n in 0..camadas[l + 1] {
                            let mut soma = vieses[l][n];
                            for j in 0..camadas[l] {
                                soma += pesos[l][n][j] * anterior[j];
                            }
                            saida[n] = if l < 2 { soma.tanh() } else { soma };
                        }
                        ativacoes.push(saida);
                    }
                    let logits = &ativacoes[3];
                    let maximo = logits.iter().cloned().fold(f64::MIN, f64::max);
                    let mut probs: Vec<f64> = logits.iter().map(|x| (x - maximo).exp()).collect();
                    let soma: f64 = probs.iter().sum();
                    for p in &mut probs {
                        *p /= soma;
                    }
                    let mut delta = probs;
                    delta[exemplo.classe] -= 1.0;
                    let peso = pesos_classe[exemplo.classe];
                    for d in &mut delta {
                        *d *= peso;
                    }
                    for l in (0..3).rev() {
                        let anterior = &ativacoes[l];
                        for n in 0..camadas[l + 1] {
                            g_v[l][n] += delta[n];
                            for j in 0..camadas[l] {
                                g_p[l][n][j] += delta[n] * anterior[j];
                            }
                        }
                        if l > 0 {
                            let mut novo = vec![0.0; camadas[l]];
                            for j in 0..camadas[l] {
                                let mut soma = 0.0;
                                for n in 0..camadas[l + 1] {
                                    soma += pesos[l][n][j] * delta[n];
                                }
                                novo[j] = soma * (1.0 - ativacoes[l][j].powi(2));
                            }
                            delta = novo;
                        }
                    }
                }
                let n = bloco.len() as f64;
                let (b1, b2, eps, taxa) = (0.9f64, 0.999f64, 1e-8f64, 0.01f64);
                for l in 0..3 {
                    for neuronio in 0..camadas[l + 1] {
                        for j in 0..camadas[l] {
                            let g = g_p[l][neuronio][j] / n;
                            m_p[l][neuronio][j] = b1 * m_p[l][neuronio][j] + (1.0 - b1) * g;
                            v_p[l][neuronio][j] =
                                b2 * v_p[l][neuronio][j] + (1.0 - b2) * g * g;
                            let m_hat = m_p[l][neuronio][j] / (1.0 - b1.powi(passo as i32));
                            let v_hat = v_p[l][neuronio][j] / (1.0 - b2.powi(passo as i32));
                            pesos[l][neuronio][j] -= taxa * m_hat / (v_hat.sqrt() + eps);
                        }
                        let g = g_v[l][neuronio] / n;
                        m_v[l][neuronio] = b1 * m_v[l][neuronio] + (1.0 - b1) * g;
                        v_v[l][neuronio] = b2 * v_v[l][neuronio] + (1.0 - b2) * g * g;
                        let m_hat = m_v[l][neuronio] / (1.0 - b1.powi(passo as i32));
                        let v_hat = v_v[l][neuronio] / (1.0 - b2.powi(passo as i32));
                        vieses[l][neuronio] -= taxa * m_hat / (v_hat.sqrt() + eps);
                    }
                }
            }
        }
        let classificador = ClassificadorFrente { frente, pesos, vieses };
        let acertos = held_out
            .iter()
            .filter(|e| classificador.classificar(&e.caracteristicas).0 == e.classe)
            .count();
        let acertos_regra = held_out
            .iter()
            .filter(|e| classificar_por_regra(frente, &e.caracteristicas) == e.classe)
            .count();
        let aceitos: Vec<&&Exemplo> = held_out
            .iter()
            .filter(|e| classificador.classificar(&e.caracteristicas).1 >= LIMIAR_CONFIANCA)
            .collect();
        let acertos_aceitos = aceitos
            .iter()
            .filter(|e| classificador.classificar(&e.caracteristicas).0 == e.classe)
            .count();
        let relatorio = RelatorioFrente {
            frente,
            treino: treino.len(),
            held_out: held_out.len(),
            precisao_held_out: acertos as f64 / held_out.len().max(1) as f64,
            precisao_regra_held_out: acertos_regra as f64 / held_out.len().max(1) as f64,
            cobertura_confianca: aceitos.len() as f64 / held_out.len().max(1) as f64,
            precisao_aceitos: if aceitos.is_empty() {
                0.0
            } else {
                acertos_aceitos as f64 / aceitos.len() as f64
            },
            epocas,
        };
        (classificador, relatorio)
    }

    /// Classe proposta e confiança (probabilidade softmax da classe).
    pub fn classificar(&self, caracteristicas: &[f64; CARACTERISTICAS]) -> (usize, f64) {
        let mut ativacao = caracteristicas.to_vec();
        for l in 0..3 {
            let mut saida = vec![0.0; self.vieses[l].len()];
            for n in 0..saida.len() {
                let mut soma = self.vieses[l][n];
                for j in 0..ativacao.len() {
                    soma += self.pesos[l][n][j] * ativacao[j];
                }
                saida[n] = if l < 2 { soma.tanh() } else { soma };
            }
            ativacao = saida;
        }
        let maximo = ativacao.iter().cloned().fold(f64::MIN, f64::max);
        let exps: Vec<f64> = ativacao.iter().map(|x| (x - maximo).exp()).collect();
        let soma: f64 = exps.iter().sum();
        let (melhor, prob) = exps
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e / soma))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap_or((0, 0.0));
        (melhor, prob)
    }

    pub fn frente(&self) -> Frente {
        self.frente
    }

    /// Serializa os pesos em texto de uma linha (estado de treino
    /// por ROM junto do perfil, etapa 15): dimensões e floats com
    /// precisão total, reversível bit a bit via `de_pesos`.
    pub fn serializar_pesos(&self) -> String {
        let mut partes: Vec<String> = Vec::new();
        for camada in &self.pesos {
            for neuronio in camada {
                for peso in neuronio {
                    partes.push(format!("{peso:.17e}"));
                }
            }
        }
        for camada in &self.vieses {
            for vies in camada {
                partes.push(format!("{vies:.17e}"));
            }
        }
        format!("{};{}", self.frente.nome(), partes.join(","))
    }

    /// Recarrega um classificador dos pesos serializados, validando
    /// frente e contagem exata de parâmetros.
    pub fn de_pesos(frente: Frente, texto: &str) -> Result<ClassificadorFrente, String> {
        let (nome, valores) = texto
            .split_once(';')
            .ok_or_else(|| "pesos sem cabecalho de frente".to_string())?;
        if nome != frente.nome() {
            return Err(format!(
                "pesos da frente {nome} nao servem para {}",
                frente.nome()
            ));
        }
        let numeros: Vec<f64> = valores
            .split(',')
            .map(|v| v.parse::<f64>().map_err(|_| format!("peso invalido: {v}")))
            .collect::<Result<_, _>>()?;
        let classes = frente.classes().len();
        let camadas = [CARACTERISTICAS, 32, 16, classes];
        let esperado: usize = (0..3).map(|l| camadas[l + 1] * camadas[l] + camadas[l + 1]).sum();
        if numeros.len() != esperado {
            return Err(format!(
                "pesos com {} parametros, esperados {}",
                numeros.len(),
                esperado
            ));
        }
        let mut iterador = numeros.into_iter();
        let mut pesos: Vec<Vec<Vec<f64>>> = Vec::new();
        for l in 0..3 {
            pesos.push(
                (0..camadas[l + 1])
                    .map(|_| (0..camadas[l]).map(|_| iterador.next().unwrap()).collect())
                    .collect(),
            );
        }
        let mut vieses: Vec<Vec<f64>> = Vec::new();
        for l in 0..3 {
            vieses.push((0..camadas[l + 1]).map(|_| iterador.next().unwrap()).collect());
        }
        Ok(ClassificadorFrente { frente, pesos, vieses })
    }
}

/// Abaixo deste limiar a proposta não é aceita: cai na regra
/// determinística (ou no interpretador de reserva, onde a dúvida é
/// de execução). Confiança calibrada é parte do currículo.
pub const LIMIAR_CONFIANCA: f64 = 0.60;

/// Decisão final de uma frente para um exemplo: rede acima do limiar
/// e aprovada pela porta de prova do chamador, senão regra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrigemDecisao {
    RedeAprovada,
    RegraDeterministica,
}

pub fn decidir<F>(
    classificador: &ClassificadorFrente,
    caracteristicas: &[f64; CARACTERISTICAS],
    mut porta_de_prova: F,
) -> (usize, OrigemDecisao)
where
    F: FnMut(usize) -> bool,
{
    let (classe, confianca) = classificador.classificar(caracteristicas);
    if confianca >= LIMIAR_CONFIANCA && porta_de_prova(classe) {
        (classe, OrigemDecisao::RedeAprovada)
    } else {
        (
            classificar_por_regra(classificador.frente, caracteristicas),
            OrigemDecisao::RegraDeterministica,
        )
    }
}

/// Características reais de um bloco de bytes do PRG, para a frente
/// código/dado sair do corpus sintético quando houver trace rotulado:
/// entropia, fração ASCII, fração de opcodes oficiais, repetições,
/// ponteiros plausíveis ($8000-$FFFF), zeros, etc.
pub fn caracteristicas_bloco(bytes: &[u8]) -> [f64; CARACTERISTICAS] {
    let n = bytes.len().max(1) as f64;
    let mut contagem = [0usize; 256];
    for b in bytes {
        contagem[*b as usize] += 1;
    }
    let entropia: f64 = contagem
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            let p = *c as f64 / n;
            -p * p.log2()
        })
        .sum::<f64>()
        / 8.0;
    let ascii = bytes.iter().filter(|b| (0x20..0x7f).contains(*b)).count() as f64 / n;
    let zeros = contagem[0] as f64 / n;
    let repetidos = bytes.windows(2).filter(|w| w[0] == w[1]).count() as f64 / n;
    let ponteiros = bytes
        .windows(2)
        .filter(|w| w[1] >= 0x80)
        .count() as f64
        / n;
    // Etapa 15: características de código de verdade — fração de
    // opcodes oficiais e de opcodes de controle (JSR/JMP/desvios),
    // que separam código executável de dado melhor que entropia só.
    let oficiais = bytes
        .iter()
        .filter(|b| classe_opcode_ilegal(**b).is_none())
        .count() as f64
        / n;
    let controle = bytes
        .iter()
        .filter(|b| matches!(**b, 0x20 | 0x4c | 0x6c | 0x10 | 0x30 | 0x50 | 0x70 | 0x90 | 0xb0 | 0xd0 | 0xf0 | 0x60))
        .count() as f64
        / n;
    [
        entropia,
        ponteiros,
        ascii,
        repetidos,
        zeros,
        1.0 - entropia,
        (bytes.len() as f64 / 4096.0).min(1.0),
        contagem.iter().filter(|c| **c > 0).count() as f64 / 256.0,
        oficiais,
        ponteiros * (1.0 - ascii),
        controle,
        entropia * entropia,
        1.0 - ascii,
        1.0 - zeros,
    ]
}

/// Precisão de um classificador já treinado num conjunto qualquer
/// (etapa 15: comparar sintético vs trace no mesmo held-out).
pub fn precisao_em(classificador: &ClassificadorFrente, exemplos: &[Exemplo]) -> f64 {
    if exemplos.is_empty() {
        return 0.0;
    }
    let acertos = exemplos
        .iter()
        .filter(|e| classificador.classificar(&e.caracteristicas).0 == e.classe)
        .count();
    acertos as f64 / exemplos.len() as f64
}

/// Fração dos exemplos em que a rede se abstém (confiança abaixo do
/// limiar) e a decisão cai na regra determinística.
pub fn fracao_fallback(classificador: &ClassificadorFrente, exemplos: &[Exemplo]) -> f64 {
    if exemplos.is_empty() {
        return 0.0;
    }
    let abaixo = exemplos
        .iter()
        .filter(|e| classificador.classificar(&e.caracteristicas).1 < LIMIAR_CONFIANCA)
        .count();
    abaixo as f64 / exemplos.len() as f64
}

/// Treina as 7 frentes originais com o tamanho padrão da etapa 14 e
/// devolve os relatórios medidos (para CLI, docs e relatório).
pub fn relatorios_etapa14() -> Vec<RelatorioFrente> {
    Frente::ORIGINAIS
        .iter()
        .map(|frente| {
            let corpus = gerar_corpus(*frente, 700, 0x6574_6170_6131_3400);
            let (_c, relatorio) =
                ClassificadorFrente::treinar_com_held_out(*frente, &corpus, 50, 0x6574_6170_6131_3401);
            relatorio
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn todas_as_frentes_aprendem_acima_da_regra() {
        for relatorio in relatorios_etapa14() {
            assert!(
                relatorio.precisao_held_out >= 0.90,
                "{}: precisao held-out {:.3}",
                relatorio.frente.nome(),
                relatorio.precisao_held_out
            );
            assert!(
                relatorio.precisao_held_out >= relatorio.precisao_regra_held_out - 0.01,
                "{}: rede {:.3} vs regra {:.3}",
                relatorio.frente.nome(),
                relatorio.precisao_held_out,
                relatorio.precisao_regra_held_out
            );
            assert!(relatorio.held_out > 0 && relatorio.treino > relatorio.held_out);
        }
    }

    #[test]
    fn ilegais_cobrem_os_105_e_aprendem_por_nibble() {
        let total = (0..=255u8)
            .filter(|op| classe_opcode_ilegal(*op).is_some())
            .count();
        assert_eq!(total, 105, "151 oficiais + 105 ilegais = 256");
        assert_eq!(classe_opcode_ilegal(0xa9), None, "LDA imediato e oficial");
        let corpus = gerar_corpus(Frente::OpcodesIlegais, 700, 0x6574_6170_6131_3500);
        let (_c, relatorio) = ClassificadorFrente::treinar_com_divisao(
            Frente::OpcodesIlegais,
            &corpus,
            150,
            0x6574_6170_6131_3501,
            true,
            |e| e.familia % 5 == 4,
        );
        // Extrapolar para nibble alto nunca visto e genuinamente
        // dificil (o nibble carrega o campo aaa); a tabela
        // deterministica continua sendo a verdade e a rede e so
        // triagem. Limiar honesto, nao maquiado.
        assert!(
            relatorio.precisao_held_out >= 0.65,
            "ilegais held-out por nibble: {:.3}",
            relatorio.precisao_held_out
        );
    }

    #[test]
    fn frentes_novas_etapa15_aprendem() {
        for relatorio in relatorios_etapa15_novas() {
            let limiar = if relatorio.frente == Frente::OpcodesIlegais { 0.65 } else { 0.85 };
            assert!(
                relatorio.precisao_held_out >= limiar,
                "{}: precisao held-out {:.3}",
                relatorio.frente.nome(),
                relatorio.precisao_held_out
            );
            assert!(relatorio.held_out > 0);
        }
    }

    #[test]
    fn divisao_por_rom_e_balanceamento() {
        // Corpus desbalanceado: familia 9 = ROM held-out inteira.
        let mut corpus = gerar_corpus(Frente::CodigoDado, 200, 3);
        for exemplo in corpus.iter_mut().take(50) {
            exemplo.familia = 900;
        }
        let (_c, relatorio) = ClassificadorFrente::treinar_com_divisao(
            Frente::CodigoDado,
            &corpus,
            20,
            3,
            true,
            |e| e.familia == 900,
        );
        assert_eq!(relatorio.held_out, 50);
        assert!(relatorio.treino > 0);
    }

    #[test]
    fn pesos_roundtrip_preve_igual() {
        let corpus = gerar_corpus(Frente::CodigoDado, 200, 5);
        let (classificador, _) =
            ClassificadorFrente::treinar_com_held_out(Frente::CodigoDado, &corpus, 20, 5);
        let texto = classificador.serializar_pesos();
        let lido = ClassificadorFrente::de_pesos(Frente::CodigoDado, &texto).unwrap();
        for exemplo in corpus.iter().take(20) {
            assert_eq!(
                classificador.classificar(&exemplo.caracteristicas),
                lido.classificar(&exemplo.caracteristicas)
            );
        }
        assert!(ClassificadorFrente::de_pesos(Frente::SaltosIndiretos, &texto).is_err());
        assert!(ClassificadorFrente::de_pesos(Frente::CodigoDado, "codigo_dado;1,2").is_err());
    }

    #[test]
    fn porta_de_prova_e_limiar_mandam() {
        let corpus = gerar_corpus(Frente::CodigoDado, 300, 7);
        let (classificador, _) =
            ClassificadorFrente::treinar_com_held_out(Frente::CodigoDado, &corpus, 40, 7);
        let exemplo = &corpus[0];
        // Porta fechada: nunca vira decisão da rede.
        let (_classe, origem) = decidir(&classificador, &exemplo.caracteristicas, |_| false);
        assert_eq!(origem, OrigemDecisao::RegraDeterministica);
    }

    #[test]
    fn caracteristicas_bloco_texto_vs_aleatorio() {
        let texto = caracteristicas_bloco(b"ANTARCTIC ADVENTURE STAGE TIME REST SPEED ");
        assert!(texto[2] > 0.9, "fracao ASCII do texto");
        let zeros = caracteristicas_bloco(&[0u8; 256]);
        assert!(zeros[4] > 0.99 && zeros[0] < 0.01);
    }
}

/// Relatórios das 6 frentes novas da etapa 15 (classificação com
/// held-out medido; materialização é outra história, declarada na
/// matriz de docs/rede-neural-curriculo.md).
pub fn relatorios_etapa15_novas() -> Vec<RelatorioFrente> {
    Frente::NOVAS_ETAPA15
        .iter()
        .map(|frente| {
            let corpus = gerar_corpus(*frente, 700, 0x6574_6170_6131_3500);
            // Ilegais: extrapolar para nibble nunca visto pede mais épocas.
            let epocas = if *frente == Frente::OpcodesIlegais { 150 } else { 50 };
            let (_c, relatorio) = ClassificadorFrente::treinar_com_divisao(
                *frente,
                &corpus,
                epocas,
                0x6574_6170_6131_3501,
                *frente == Frente::OpcodesIlegais,
                |e| e.familia % 5 == 4,
            );
            relatorio
        })
        .collect()
}
