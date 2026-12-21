// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Rede neural local para o mapeamento de cor NES -> GBC (etapa 13).
//!
//! Regra dura mantida: **a rede propõe, a prova dispõe**. A rede
//! aprende a sugerir um RGB555 para cada (índice NES, contexto
//! backdrop/fundo/sprite, ênfase do $2001, política de paleta); a
//! sugestão só entra na tabela gerada se o erro de cor exato,
//! calculado no PC, for menor que o da conversão determinística.
//! Nada da rede vai para a ROM: ela só decide constantes em tempo de
//! compilação, como o resto do perfil.
//!
//! Corpus: pares (índice, contexto, ênfase, política) -> RGB555 alvo,
//! onde o alvo é o melhor candidato de uma busca local por distância
//! perceptual (ΔE CIE76 em Lab) entre a cor *vista* — simulando a
//! lavagem do LCD reflexivo do GBC na política `viva-lcd`, ou o valor
//! cru num monitor na política `fiel` — e a referência NES com a
//! ênfase aplicada. A busca é determinística e barata no PC; a rede
//! é treinada para aproximá-la e avaliada em conjunto reservado
//! (held-out) contra a conversão determinística e contra o ótimo da
//! busca. Se a rede não ganhar medido, ela fica desligada no perfil
//! (`desempenho.rede_neural = nao`, o padrão) e o número é declarado.
//!
//! Referência de cor: paleta clássica do 2C02 em RGB888. O NES não
//! tem um RGB único (o 2C02 gera vídeo composto NTSC; ver a
//! discussão na NESdev Wiki, "PPU palettes"), então a referência é
//! declarada e é contra ela que todo erro aqui é medido.

use crate::GeradorDeterministico;

/// Referência NES em RGB888 (paleta clássica do 2C02). $0D-$0F,
/// $1D-$1F, $2E-$2F e $3E-$3F são preto no hardware.
pub const PALETA_REFERENCIA_RGB888: [(u8, u8, u8); 64] = [
    (0x7c, 0x7c, 0x7c), (0x00, 0x00, 0xfc), (0x00, 0x00, 0xbc), (0x44, 0x28, 0xbc),
    (0x94, 0x00, 0x84), (0xa8, 0x00, 0x20), (0xa8, 0x10, 0x00), (0x88, 0x14, 0x00),
    (0x50, 0x30, 0x00), (0x00, 0x78, 0x00), (0x00, 0x68, 0x00), (0x00, 0x58, 0x00),
    (0x00, 0x40, 0x58), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),
    (0xbc, 0xbc, 0xbc), (0x00, 0x78, 0xf8), (0x00, 0x58, 0xf8), (0x68, 0x44, 0xfc),
    (0xd8, 0x00, 0xcc), (0xe4, 0x00, 0x58), (0xf8, 0x38, 0x00), (0xe4, 0x5c, 0x10),
    (0xac, 0x7c, 0x00), (0x00, 0xb8, 0x00), (0x00, 0xa8, 0x00), (0x00, 0xa8, 0x44),
    (0x00, 0x88, 0x88), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),
    (0xf8, 0xf8, 0xf8), (0x3c, 0xbc, 0xfc), (0x68, 0x88, 0xfc), (0x98, 0x78, 0xf8),
    (0xf8, 0x78, 0xf8), (0xf8, 0x58, 0x98), (0xf8, 0x78, 0x58), (0xfc, 0xa0, 0x44),
    (0xf8, 0xb8, 0x00), (0xb8, 0xf8, 0x18), (0x58, 0xd8, 0x54), (0x58, 0xf8, 0x98),
    (0x00, 0xe8, 0xd8), (0x78, 0x78, 0x78), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),
    (0xfc, 0xfc, 0xfc), (0xa4, 0xe4, 0xfc), (0xb8, 0xb8, 0xf8), (0xd8, 0xb8, 0xf8),
    (0xf8, 0xb8, 0xf8), (0xf8, 0xa4, 0xc0), (0xf0, 0xd0, 0xb0), (0xfc, 0xe0, 0xa8),
    (0xf8, 0xd8, 0x78), (0xd8, 0xf8, 0x78), (0xb8, 0xf8, 0xb8), (0xb8, 0xf8, 0xd8),
    (0x00, 0xfc, 0xfc), (0xf8, 0xd8, 0xf8), (0x00, 0x00, 0x00), (0x00, 0x00, 0x00),
];

/// Tabela das etapas até a 12 (`apresentacao.paleta = legada`):
/// escura e apagada, branco em 29/31, $20 = $30, azul $12 roxo,
/// amarelo $38 esverdeado. Saída de emergência e prova histórica.
pub const PALETA_RGB555_LEGADA: [u16; 64] = [
    0x294a, 0x3860, 0x4841, 0x4406, 0x3008, 0x180b, 0x000a, 0x0067,
    0x00a4, 0x00e1, 0x0100, 0x00e0, 0x1cc0, 0x0000, 0x0000, 0x0000,
    0x4e53, 0x6121, 0x74c6, 0x706b, 0x5851, 0x3054, 0x1093, 0x00ef,
    0x016a, 0x01c5, 0x01e1, 0x15c0, 0x3d80, 0x0000, 0x0000, 0x0000,
    0x77bd, 0x7669, 0x75ef, 0x7596, 0x755c, 0x597d, 0x31bd, 0x123a,
    0x02b4, 0x030e, 0x1349, 0x3727, 0x66c7, 0x1ce7, 0x0000, 0x0000,
    0x77bd, 0x7735, 0x76f7, 0x76da, 0x76bd, 0x6abd, 0x5add, 0x4b1c,
    0x3f59, 0x3f76, 0x4b95, 0x5b93, 0x7354, 0x5294, 0x0000, 0x0000,
];

/// Política de paleta (espelho de `perfil::PoliticaPaleta`, sem
/// depender do crate perfil: quem chama traduz).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoliticaCor {
    VivaLcd,
    Fiel,
    Legada,
}

impl PoliticaCor {
    pub fn nome(self) -> &'static str {
        match self {
            Self::VivaLcd => "viva-lcd",
            Self::Fiel => "fiel",
            Self::Legada => "legada",
        }
    }
}

/// Contexto em que a cor aparece. Fisicamente a cor é a mesma nos
/// três (backdrop universal, fundo e sprite usam a mesma tabela);
/// o contexto entra no corpus para a rede aprender essa invariância
/// e o held-out provar que ela não inventa diferença.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextoCor {
    Backdrop,
    Fundo,
    Sprite,
}

impl ContextoCor {
    fn indice(self) -> usize {
        match self {
            Self::Backdrop => 0,
            Self::Fundo => 1,
            Self::Sprite => 2,
        }
    }
}

/// Canais (R, G, B) de um RGB555 do GBC: R bits 0-4, G 5-9, B 10-14.
pub fn canais555(cor: u16) -> (u8, u8, u8) {
    ((cor & 31) as u8, ((cor >> 5) & 31) as u8, ((cor >> 10) & 31) as u8)
}

pub fn empacotar555(r: u8, g: u8, b: u8) -> u16 {
    (r.min(31) as u16) | ((g.min(31) as u16) << 5) | ((b.min(31) as u16) << 10)
}

fn canal555(valor: f64) -> u16 {
    valor.round().clamp(0.0, 31.0) as u16
}

/// Conversão determinística (a que a rede precisa vencer):
/// `fiel` arredonda a referência para 5 bits; `viva-lcd` aplica
/// antes a inversa do modelo de lavagem do LCD; `legada` é a
/// tabela histórica. Gerada no PC, constante na ROM.
pub fn tabela_deterministica(politica: PoliticaCor) -> [u16; 64] {
    if politica == PoliticaCor::Legada {
        return PALETA_RGB555_LEGADA;
    }
    // Inversa de M = [[26,4,2],[0,24,8],[6,4,22]]/32 (lavagem do LCD
    // reflexivo: mistura de canais e teto em 30/31; modelo popular
    // de emuladores, descrito no artigo de cor do bsnes).
    const INVERSA: [[f64; 3]; 3] = [
        [1.2400, -0.2000, -0.0400],
        [0.1200, 1.4000, -0.5200],
        [-0.3600, -0.2000, 1.5600],
    ];
    let mut tabela = [0u16; 64];
    for (indice, &(r, g, b)) in PALETA_REFERENCIA_RGB888.iter().enumerate() {
        let referencia = [
            r as f64 * 31.0 / 255.0,
            g as f64 * 31.0 / 255.0,
            b as f64 * 31.0 / 255.0,
        ];
        let canais = if politica == PoliticaCor::VivaLcd {
            [
                INVERSA[0][0] * referencia[0] + INVERSA[0][1] * referencia[1] + INVERSA[0][2] * referencia[2],
                INVERSA[1][0] * referencia[0] + INVERSA[1][1] * referencia[1] + INVERSA[1][2] * referencia[2],
                INVERSA[2][0] * referencia[0] + INVERSA[2][1] * referencia[1] + INVERSA[2][2] * referencia[2],
            ]
        } else {
            referencia
        };
        tabela[indice] =
            canal555(canais[0]) | (canal555(canais[1]) << 5) | (canal555(canais[2]) << 10);
    }
    tabela
}

/// Como o LCD reflexivo do GBC mostra um RGB555, pelo modelo de
/// lavagem M (canais em 0..31, teto 30: branco do LCD não é branco).
pub fn simular_lcd(cor: u16) -> [f64; 3] {
    let (r, g, b) = canais555(cor);
    let (r, g, b) = (r as f64, g as f64, b as f64);
    [
        ((26.0 * r + 4.0 * g + 2.0 * b) / 32.0).min(30.0),
        ((24.0 * g + 8.0 * b) / 32.0).min(30.0),
        ((6.0 * r + 4.0 * g + 22.0 * b) / 32.0).min(30.0),
    ]
}

/// Referência com a ênfase do $2001 aplicada (bits 5/6/7 = R/G/B no
/// NTSC): canal não enfatizado atenuado a 3/4, a mesma aproximação
/// que o runtime SM83 aplica na sombra RGB555.
fn referencia_com_enfase(indice: u8, enfase: u8) -> [f64; 3] {
    let (r, g, b) = PALETA_REFERENCIA_RGB888[(indice & 0x3f) as usize];
    let mut canais = [r as f64, g as f64, b as f64];
    if enfase != 0 {
        for (canal, bit) in canais.iter_mut().zip([5u8, 6, 7]) {
            if enfase & (1 << bit) == 0 {
                *canal *= 0.75;
            }
        }
    }
    canais
}

/// RGB888 (0..255) -> CIE Lab (D65), para distância perceptual.
fn rgb_para_lab(rgb: [f64; 3]) -> [f64; 3] {
    let linear = |v: f64| {
        let v = (v / 255.0).clamp(0.0, 1.0);
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (linear(rgb[0]), linear(rgb[1]), linear(rgb[2]));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Erro de cor perceptual (ΔE CIE76) de um candidato RGB555 para o
/// índice NES, na política e ênfase dadas: compara a cor vista
/// (LCD simulado na `viva-lcd`, valor cru na `fiel`/`legada`) com a
/// referência enfatizada. É a prova exata da porta: calculada no
/// PC, sem rede no meio.
pub fn erro_cor(indice: u8, candidato: u16, politica: PoliticaCor, enfase: u8) -> f64 {
    let vista = if politica == PoliticaCor::VivaLcd {
        let lcd = simular_lcd(candidato);
        [lcd[0] * 255.0 / 31.0, lcd[1] * 255.0 / 31.0, lcd[2] * 255.0 / 31.0]
    } else {
        let (r, g, b) = canais555(candidato);
        [r as f64 * 255.0 / 31.0, g as f64 * 255.0 / 31.0, b as f64 * 255.0 / 31.0]
    };
    let alvo = rgb_para_lab(referencia_com_enfase(indice, enfase));
    let vista = rgb_para_lab(vista);
    ((alvo[0] - vista[0]).powi(2) + (alvo[1] - vista[1]).powi(2) + (alvo[2] - vista[2]).powi(2)).sqrt()
}

/// Candidato determinístico já com a ênfase que o runtime aplicaria
/// (canal não enfatizado vira `c - c/4` em 5 bits).
pub fn candidato_deterministico(indice: u8, politica: PoliticaCor, enfase: u8) -> u16 {
    let base = tabela_deterministica(politica)[(indice & 0x3f) as usize];
    if enfase == 0 {
        return base;
    }
    let (r, g, b) = canais555(base);
    let atenuar = |c: u8, bit: u8| if enfase & (1 << bit) != 0 { c } else { c - c / 4 };
    empacotar555(atenuar(r, 5), atenuar(g, 6), atenuar(b, 7))
}

/// Melhor RGB555 por busca local perceptual ao redor do candidato
/// determinístico (±6 por canal): o alvo do corpus e o teto que a
/// rede tenta alcançar. Busca exaustiva nos 32.768 candidatos seria
/// igualmente barata no PC — declarado: a rede não é necessária
/// para achar o ótimo, ela é treinada e medida contra ele.
pub fn melhor_candidato(indice: u8, politica: PoliticaCor, enfase: u8) -> (u16, f64) {
    let centro = candidato_deterministico(indice, politica, enfase);
    let (cr, cg, cb) = canais555(centro);
    let mut melhor = centro;
    let mut melhor_erro = erro_cor(indice, centro, politica, enfase);
    for dr in -6i16..=6 {
        for dg in -6i16..=6 {
            for db in -6i16..=6 {
                let r = cr as i16 + dr;
                let g = cg as i16 + dg;
                let b = cb as i16 + db;
                if !(0..=31).contains(&r) || !(0..=31).contains(&g) || !(0..=31).contains(&b) {
                    continue;
                }
                let candidato = empacotar555(r as u8, g as u8, b as u8);
                let erro = erro_cor(indice, candidato, politica, enfase);
                if erro < melhor_erro {
                    melhor_erro = erro;
                    melhor = candidato;
                }
            }
        }
    }
    (melhor, melhor_erro)
}

/// Amostra do corpus de cor.
#[derive(Clone, Copy, Debug)]
pub struct ExemploCor {
    pub indice: u8,
    pub contexto: ContextoCor,
    /// Bits 5-7 do $2001 (0 = sem ênfase).
    pub enfase: u8,
    pub politica: PoliticaCor,
    /// RGB555 alvo (ótimo da busca perceptual).
    pub alvo: u16,
    pub erro_alvo: f64,
    pub erro_deterministico: f64,
}

impl ExemploCor {
    fn vetor(&self) -> [f64; 12] {
        let (r, g, b) = PALETA_REFERENCIA_RGB888[(self.indice & 0x3f) as usize];
        let mut v = [0.0; 12];
        v[0] = r as f64 / 255.0;
        v[1] = g as f64 / 255.0;
        v[2] = b as f64 / 255.0;
        v[3] = (self.indice >> 4) as f64 / 3.0;
        v[4] = (self.indice & 15) as f64 / 15.0;
        v[5 + self.contexto.indice()] = 1.0;
        v[8] = if self.enfase & 0x20 != 0 { 1.0 } else { 0.0 };
        v[9] = if self.enfase & 0x40 != 0 { 1.0 } else { 0.0 };
        v[10] = if self.enfase & 0x80 != 0 { 1.0 } else { 0.0 };
        v[11] = if self.politica == PoliticaCor::VivaLcd { 1.0 } else { 0.0 };
        v
    }

    /// Reservado (held-out) por hash determinístico da combinação:
    /// a rede nunca treina nestas amostras.
    fn reservado(&self) -> bool {
        let chave = (self.indice as u32) * 131
            + (self.contexto.indice() as u32) * 17
            + ((self.enfase >> 5) as u32) * 7
            + if self.politica == PoliticaCor::VivaLcd { 3 } else { 0 };
        chave % 5 == 4
    }
}

/// Corpus completo: 64 índices × 3 contextos × 8 ênfases × 2
/// políticas = 3.072 amostras com alvo da busca perceptual.
pub fn gerar_corpus_cor() -> Vec<ExemploCor> {
    let mut corpus = Vec::with_capacity(3072);
    for politica in [PoliticaCor::VivaLcd, PoliticaCor::Fiel] {
        for indice in 0..64u8 {
            for contexto in [ContextoCor::Backdrop, ContextoCor::Fundo, ContextoCor::Sprite] {
                for enfase_bits in 0..8u8 {
                    let enfase = enfase_bits << 5;
                    let (alvo, erro_alvo) = melhor_candidato(indice, politica, enfase);
                    let deterministico = candidato_deterministico(indice, politica, enfase);
                    corpus.push(ExemploCor {
                        indice,
                        contexto,
                        enfase,
                        politica,
                        alvo,
                        erro_alvo,
                        erro_deterministico: erro_cor(indice, deterministico, politica, enfase),
                    });
                }
            }
        }
    }
    corpus
}

/// Relatório medido do treino de cor: held-out contra a conversão
/// determinística e contra o ótimo da busca.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelatorioRedeCor {
    pub treino: usize,
    pub held_out: usize,
    pub epocas: usize,
    /// ΔE médio no held-out: rede, determinística e ótimo da busca.
    pub erro_rede_held_out: f64,
    pub erro_deterministico_held_out: f64,
    pub erro_otimo_held_out: f64,
    /// Fração do held-out em que a sugestão da rede vence (ΔE menor)
    /// a conversão determinística.
    pub fracao_vitorias_held_out: f64,
}

/// MLP de regressão 12 -> 48 -> 48 -> 3 (tanh, saída sigmoide =
/// canal/31), Adam, semente fixa: mesmo corpus = mesmos pesos.
pub struct RedeCor {
    pesos: Vec<Vec<Vec<f64>>>,
    vieses: Vec<Vec<f64>>,
}

impl RedeCor {
    pub fn treinar(corpus: &[ExemploCor], epocas: usize, semente: u64) -> (RedeCor, RelatorioRedeCor) {
        let treino: Vec<&ExemploCor> = corpus.iter().filter(|e| !e.reservado()).collect();
        let held_out: Vec<&ExemploCor> = corpus.iter().filter(|e| e.reservado()).collect();
        let camadas = [12usize, 48, 48, 3];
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
        let lote = 64usize;
        let mut indices: Vec<usize> = (0..treino.len()).collect();
        for _epoca in 0..epocas {
            gerador.embaralhar(&mut indices);
            for bloco in indices.chunks(lote) {
                passo += 1;
                let mut g_p: Vec<Vec<Vec<f64>>> =
                    pesos.iter().map(|c| c.iter().map(|n| vec![0.0; n.len()]).collect()).collect();
                let mut g_v: Vec<Vec<f64>> = vieses.iter().map(|c| vec![0.0; c.len()]).collect();
                for &indice in bloco {
                    let exemplo = treino[indice];
                    let entrada = exemplo.vetor();
                    let mut ativacoes: Vec<Vec<f64>> = vec![entrada.to_vec()];
                    for l in 0..3 {
                        let anterior = &ativacoes[l];
                        let mut saida = vec![0.0; camadas[l + 1]];
                        for n in 0..camadas[l + 1] {
                            let mut soma = vieses[l][n];
                            for j in 0..camadas[l] {
                                soma += pesos[l][n][j] * anterior[j];
                            }
                            saida[n] = if l < 2 {
                                soma.tanh()
                            } else {
                                1.0 / (1.0 + (-soma).exp())
                            };
                        }
                        ativacoes.push(saida);
                    }
                    let (tr, tg, tb) = canais555(exemplo.alvo);
                    let alvo = [tr as f64 / 31.0, tg as f64 / 31.0, tb as f64 / 31.0];
                    let mut delta: Vec<f64> = (0..3)
                        .map(|n| {
                            let saida = ativacoes[3][n];
                            (saida - alvo[n]) * saida * (1.0 - saida)
                        })
                        .collect();
                    for l in (0..3).rev() {
                        let anterior = &ativacoes[l];
                        for n in 0..camadas[l + 1] {
                            g_v[l][n] += delta[n];
                            for j in 0..camadas[l] {
                                g_p[l][n][j] += delta[n] * anterior[j];
                            }
                        }
                        if l > 0 {
                            let mut novo_delta = vec![0.0; camadas[l]];
                            for j in 0..camadas[l] {
                                let mut soma = 0.0;
                                for n in 0..camadas[l + 1] {
                                    soma += pesos[l][n][j] * delta[n];
                                }
                                novo_delta[j] = soma * (1.0 - ativacoes[l][j].powi(2));
                            }
                            delta = novo_delta;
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
                            v_p[l][neuronio][j] = b2 * v_p[l][neuronio][j] + (1.0 - b2) * g * g;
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
        let rede = RedeCor { pesos, vieses };
        let (mut soma_rede, mut soma_det, mut soma_otimo, mut vitorias) = (0.0, 0.0, 0.0, 0usize);
        for exemplo in &held_out {
            let sugestao = rede.sugerir(exemplo.indice, exemplo.contexto, exemplo.enfase, exemplo.politica);
            let erro_rede = erro_cor(exemplo.indice, sugestao, exemplo.politica, exemplo.enfase);
            soma_rede += erro_rede;
            soma_det += exemplo.erro_deterministico;
            soma_otimo += exemplo.erro_alvo;
            if erro_rede < exemplo.erro_deterministico {
                vitorias += 1;
            }
        }
        let total = held_out.len().max(1) as f64;
        let relatorio = RelatorioRedeCor {
            treino: treino.len(),
            held_out: held_out.len(),
            epocas,
            erro_rede_held_out: soma_rede / total,
            erro_deterministico_held_out: soma_det / total,
            erro_otimo_held_out: soma_otimo / total,
            fracao_vitorias_held_out: vitorias as f64 / total,
        };
        (rede, relatorio)
    }

    /// Sugestão da rede (proposta, não decisão): RGB555 arredondado
    /// da saída sigmoide. Quem aceita é a porta de prova.
    pub fn sugerir(&self, indice: u8, contexto: ContextoCor, enfase: u8, politica: PoliticaCor) -> u16 {
        let exemplo = ExemploCor {
            indice,
            contexto,
            enfase,
            politica,
            alvo: 0,
            erro_alvo: 0.0,
            erro_deterministico: 0.0,
        };
        let mut ativacao = exemplo.vetor().to_vec();
        for l in 0..3 {
            let mut saida = vec![0.0; self.vieses[l].len()];
            for n in 0..saida.len() {
                let mut soma = self.vieses[l][n];
                for j in 0..ativacao.len() {
                    soma += self.pesos[l][n][j] * ativacao[j];
                }
                saida[n] = if l < 2 { soma.tanh() } else { 1.0 / (1.0 + (-soma).exp()) };
            }
            ativacao = saida;
        }
        empacotar555(
            canal555(ativacao[0] * 31.0) as u8,
            canal555(ativacao[1] * 31.0) as u8,
            canal555(ativacao[2] * 31.0) as u8,
        )
    }
}

/// Resultado da porta de prova sobre a tabela de uma política.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelatorioPortaCor {
    pub aceitas: usize,
    /// ΔE médio das 64 cores (sem ênfase) antes e depois da porta.
    pub erro_medio_antes: f64,
    pub erro_medio_depois: f64,
}

/// Porta de prova: para cada índice, a sugestão da rede (contexto
/// fundo, sem ênfase — é a entrada que a tabela guarda; ênfase o
/// runtime aplica depois) só substitui a determinística se o ΔE
/// exato for menor. Sugestão pior ou igual é descartada, sempre.
pub fn aplicar_porta(rede: &RedeCor, politica: PoliticaCor) -> ([u16; 64], RelatorioPortaCor) {
    let base = tabela_deterministica(politica);
    let mut tabela = base;
    let (mut aceitas, mut soma_antes, mut soma_depois) = (0usize, 0.0, 0.0);
    for indice in 0..64u8 {
        let erro_antes = erro_cor(indice, base[indice as usize], politica, 0);
        let sugestao = rede.sugerir(indice, ContextoCor::Fundo, 0, politica);
        let erro_sugestao = erro_cor(indice, sugestao, politica, 0);
        soma_antes += erro_antes;
        if erro_sugestao < erro_antes {
            tabela[indice as usize] = sugestao;
            aceitas += 1;
            soma_depois += erro_sugestao;
        } else {
            soma_depois += erro_antes;
        }
    }
    (
        tabela,
        RelatorioPortaCor {
            aceitas,
            erro_medio_antes: soma_antes / 64.0,
            erro_medio_depois: soma_depois / 64.0,
        },
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn deterministica_corrige_os_erros_da_legada() {
        let fiel = tabela_deterministica(PoliticaCor::Fiel);
        let viva = tabela_deterministica(PoliticaCor::VivaLcd);
        // Branco maximo em 31/31 e cinzas distintos (legada: 29 e $20=$30).
        assert_eq!(canais555(fiel[0x30]), (31, 31, 31));
        assert_eq!(canais555(viva[0x30]), (31, 31, 31));
        let cinzas: Vec<u8> = [0x00, 0x10, 0x20, 0x30].iter().map(|&i| canais555(fiel[i]).0).collect();
        assert!(cinzas.windows(2).all(|par| par[0] < par[1]), "{cinzas:?}");
        // Azul $12 azul (legada era roxo: R=G=6, B=29).
        let (r, g, b) = canais555(fiel[0x12]);
        assert!(r < g && g < b, "fiel $12 = ({r},{g},{b})");
        let (r, _g, b) = canais555(viva[0x12]);
        assert!(r == 0 && b == 31, "viva $12 = ({r},_,{b})");
        // Amarelo $38 amarelo palido, nao esverdeado (legada G>R).
        let (r, g, _b) = canais555(fiel[0x38]);
        assert!(r > g, "fiel $38 = ({r},{g},_)");
        // Erro medio: legada muito pior que fiel/viva nas suas politicas.
        let medio = |tabela: [u16; 64], politica: PoliticaCor| {
            (0..64u8).map(|i| erro_cor(i, tabela[i as usize], politica, 0)).sum::<f64>() / 64.0
        };
        assert!(medio(PALETA_RGB555_LEGADA, PoliticaCor::VivaLcd) > medio(viva, PoliticaCor::VivaLcd) * 2.0);
        assert!(medio(fiel, PoliticaCor::Fiel) < 1.5);
        // Viva vence fiel quando a cor e vista no LCD simulado.
        assert!(medio(viva, PoliticaCor::VivaLcd) < medio(fiel, PoliticaCor::VivaLcd));
    }

    #[test]
    fn enfase_e_cinza_no_candidato() {
        // Sem enfase, candidato = tabela; com enfase so no vermelho,
        // verde/azul atenuam a c - c/4 (a regra do runtime SM83).
        let base = candidato_deterministico(0x30, PoliticaCor::Fiel, 0);
        assert_eq!(canais555(base), (31, 31, 31));
        let enfatizado = candidato_deterministico(0x30, PoliticaCor::Fiel, 0x20);
        assert_eq!(canais555(enfatizado), (31, 24, 24));
    }

    #[test]
    fn rede_cor_treina_e_porta_so_aceita_melhora() {
        // Corpus reduzido no teste (politica viva, sem enfase) para a
        // suite continuar rapida; o treino completo roda na conversao
        // com desempenho.rede_neural = sim e no exemplo treinar_cor.
        let corpus: Vec<ExemploCor> = gerar_corpus_cor()
            .into_iter()
            .filter(|e| e.politica == PoliticaCor::VivaLcd && e.enfase == 0)
            .collect();
        assert_eq!(corpus.len(), 192);
        let (rede, relatorio) = RedeCor::treinar(&corpus, 120, 13);
        assert!(relatorio.held_out > 0);
        assert!(
            relatorio.erro_rede_held_out < relatorio.erro_deterministico_held_out * 1.5,
            "rede {} vs deterministica {}",
            relatorio.erro_rede_held_out,
            relatorio.erro_deterministico_held_out
        );
        let (_tabela, porta) = aplicar_porta(&rede, PoliticaCor::VivaLcd);
        assert!(porta.erro_medio_depois <= porta.erro_medio_antes);
    }
}
