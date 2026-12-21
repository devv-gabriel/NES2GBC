// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Rede neural local para ranquear candidatos de otimização da IR.
//!
//! Regra dura do projeto: **a rede propõe, a prova determinística
//! dispõe**. A rede só ordena candidatos (equivalência nativa, fusão,
//! ordenação de apresentação) por ganho previsto; nada vira
//! [`PropostaAprovada`] — o único tipo que o integrador deve aceitar
//! para mexer na ROM — sem passar por [`passar_pela_porta`], onde um
//! verificador determinístico fornecido pelo chamador (diferencial,
//! testes, prova de equivalência) aprova ou rejeita cada proposta.
//! `PropostaAprovada` tem campos privados e nenhum construtor público,
//! `Default` ou `From`: pela API pública é impossível forjá-la.
//!
//! A rede é um perceptron multicamada (MLP) com retropropagação e
//! otimizador Adam, escrito do zero, sem dependências. Tudo é
//! determinístico: inicialização e embaralhamento usam um LCG próprio
//! com semente fixa, então mesma semente + mesmos dados = mesmos pesos,
//! bit a bit. O treino roda no PC em milissegundos/segundos e nada da
//! rede é embutido na ROM gerada — ela só decide a ordem em que os
//! candidatos são tentados e provados em tempo de compilação.

use std::fmt;

pub mod cor;
pub mod curriculo;
pub mod laco;

// ---------------------------------------------------------------------------
// Tipos do domínio: candidatos de otimização da IR
// ---------------------------------------------------------------------------

/// Tipo de otimização que o candidato representa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TipoOtimizacao {
    /// Substituir um padrão da IR por uma equivalência nativa SM83.
    EquivalenciaNativa,
    /// Fundir instruções/blocos vizinhos numa sequência mais curta.
    Fusao,
    /// Reordenar a apresentação (ex.: ordem de escrita na tela/HUD).
    OrdenacaoApresentacao,
}

impl TipoOtimizacao {
    fn indice(self) -> usize {
        match self {
            TipoOtimizacao::EquivalenciaNativa => 0,
            TipoOtimizacao::Fusao => 1,
            TipoOtimizacao::OrdenacaoApresentacao => 2,
        }
    }
}

/// Características medidas de um padrão/bloco da IR, todas colhidas no
/// PC (análise estática + trace do oráculo). Unidades declaradas para o
/// integrador não adivinhar escala.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caracteristicas {
    /// Número de instruções da IR no padrão/bloco.
    pub tamanho: f64,
    /// Contagem de efeitos colaterais (escritas em memória/PPU/APU,
    /// chamadas) que limitam a transformação.
    pub efeitos_colaterais: f64,
    /// Contagem de acessos dinâmicos (endereço só conhecido em execução).
    pub acessos_dinamicos: f64,
    /// Custo estimado em ciclos SM83 por execução, sem a otimização.
    pub custo_estimado: f64,
    /// Execuções por quadro medidas no trace do oráculo.
    pub frequencia_trace: f64,
    /// Registradores vivos na entrada do bloco (pressão de registradores).
    pub registradores_vivos: f64,
    /// Ramificações dentro do bloco.
    pub ramificacoes: f64,
}

impl Caracteristicas {
    /// Vetor de entrada da rede: transformações `ln(1+x)` nas grandezas
    /// de cauda longa + one-hot do tipo. A padronização (média/desvio do
    /// conjunto de treino) é aplicada depois, dentro da rede.
    fn vetor(&self, tipo: TipoOtimizacao) -> [f64; DIMENSAO_ENTRADA] {
        let mut v = [0.0; DIMENSAO_ENTRADA];
        v[0] = (1.0 + self.tamanho.max(0.0)).ln();
        v[1] = self.efeitos_colaterais;
        v[2] = (1.0 + self.acessos_dinamicos.max(0.0)).ln();
        v[3] = (1.0 + self.custo_estimado.max(0.0)).ln();
        v[4] = (1.0 + self.frequencia_trace.max(0.0)).ln();
        v[5] = self.registradores_vivos;
        v[6] = self.ramificacoes;
        v[7 + tipo.indice()] = 1.0;
        v
    }

    fn finitas(&self) -> bool {
        [
            self.tamanho,
            self.efeitos_colaterais,
            self.acessos_dinamicos,
            self.custo_estimado,
            self.frequencia_trace,
            self.registradores_vivos,
            self.ramificacoes,
        ]
        .iter()
        .all(|x| x.is_finite())
    }
}

/// Um candidato de otimização aguardando decisão. O `id` é do chamador
/// (ex.: índice do padrão na IR) e volta intacto nas propostas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidato {
    pub id: u64,
    pub tipo: TipoOtimizacao,
    pub caracteristicas: Caracteristicas,
}

/// Exemplo rotulado para treino: candidato + ganho **medido** (ciclos
/// economizados por quadro, medidos aplicando a otimização e rodando o
/// diferencial/benchmark — nunca ganho previsto pela própria rede).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExemploRotulado {
    pub candidato: Candidato,
    pub ganho_medido: f64,
}

// ---------------------------------------------------------------------------
// Gerador determinístico (LCG próprio, sem rand externo)
// ---------------------------------------------------------------------------

/// LCG de 64 bits (constantes de Knuth/MMIX). Determinístico entre
/// plataformas: só aritmética inteira com wrap.
#[derive(Clone, Debug)]
pub struct GeradorDeterministico {
    estado: u64,
}

impl GeradorDeterministico {
    pub fn novo(semente: u64) -> Self {
        // Evita o estado zero degenerado.
        GeradorDeterministico {
            estado: semente ^ 0x9e37_79b9_7f4a_7c15,
        }
    }

    /// Próximo valor de 53 bits (os bits altos do LCG, de melhor qualidade).
    pub fn proximo_u64(&mut self) -> u64 {
        self.estado = self
            .estado
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.estado >> 11
    }

    /// Uniforme em [0, 1).
    pub fn proximo_f64(&mut self) -> f64 {
        self.proximo_u64() as f64 / (1u64 << 53) as f64
    }

    /// Uniforme em [minimo, maximo).
    pub fn faixa(&mut self, minimo: f64, maximo: f64) -> f64 {
        minimo + (maximo - minimo) * self.proximo_f64()
    }

    fn embaralhar<T>(&mut self, itens: &mut [T]) {
        for i in (1..itens.len()).rev() {
            let j = (self.proximo_u64() % (i as u64 + 1)) as usize;
            itens.swap(i, j);
        }
    }
}

// ---------------------------------------------------------------------------
// A rede: MLP com retropropagação + Adam
// ---------------------------------------------------------------------------

const DIMENSAO_ENTRADA: usize = 10; // 7 características + one-hot de 3 tipos

/// Configuração do treino. O padrão treina em bem menos de um segundo
/// para conjuntos de poucos milhares de exemplos.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfigTreino {
    /// Semente do LCG (inicialização + embaralhamento). Fixa = reprodutível.
    pub semente: u64,
    /// Neurônios das duas camadas ocultas (ativação tanh).
    pub ocultos: [usize; 2],
    pub epocas: usize,
    pub tamanho_lote: usize,
    pub taxa_aprendizado: f64,
}

impl Default for ConfigTreino {
    fn default() -> Self {
        ConfigTreino {
            semente: 0x6e65_7332_6762_6301, // "nes2gbc\1"
            ocultos: [24, 12],
            epocas: 90,
            tamanho_lote: 32,
            taxa_aprendizado: 0.01,
        }
    }
}

/// Erros de treino/uso, em pt-BR.
#[derive(Clone, Debug, PartialEq)]
pub enum ErroRede {
    ConjuntoVazio,
    ValorNaoFinito,
    ConfigInvalida(&'static str),
}

impl fmt::Display for ErroRede {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroRede::ConjuntoVazio => write!(f, "conjunto de treino vazio"),
            ErroRede::ValorNaoFinito => {
                write!(f, "característica ou ganho não finito (NaN/infinito)")
            }
            ErroRede::ConfigInvalida(motivo) => write!(f, "configuração inválida: {motivo}"),
        }
    }
}

impl std::error::Error for ErroRede {}

/// Estatísticas do treino, para o chamador registrar o que foi feito.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelatorioTreino {
    pub exemplos: usize,
    pub epocas: usize,
    /// Erro quadrático médio inicial/final, na escala do ganho medido.
    pub eqm_inicial: f64,
    pub eqm_final: f64,
}

/// MLP treinada. Pesos e normalização são privados: só se usa via
/// [`RedeNeural::prever_ganho`] e [`RedeNeural::propor_ordenado`].
#[derive(Clone, Debug)]
pub struct RedeNeural {
    /// pesos[camada][neurônio][entrada]; última camada tem 1 neurônio linear.
    pesos: Vec<Vec<Vec<f64>>>,
    vieses: Vec<Vec<f64>>,
    media_entrada: [f64; DIMENSAO_ENTRADA],
    desvio_entrada: [f64; DIMENSAO_ENTRADA],
    media_alvo: f64,
    desvio_alvo: f64,
}

impl RedeNeural {
    /// Treina a partir de exemplos rotulados com ganho medido.
    pub fn treinar(
        exemplos: &[ExemploRotulado],
        config: &ConfigTreino,
    ) -> Result<(RedeNeural, RelatorioTreino), ErroRede> {
        if exemplos.is_empty() {
            return Err(ErroRede::ConjuntoVazio);
        }
        if config.ocultos.contains(&0) {
            return Err(ErroRede::ConfigInvalida("camada oculta com zero neurônios"));
        }
        if config.epocas == 0 || config.tamanho_lote == 0 {
            return Err(ErroRede::ConfigInvalida("épocas e tamanho de lote devem ser > 0"));
        }
        if !config.taxa_aprendizado.is_finite() || config.taxa_aprendizado <= 0.0 {
            return Err(ErroRede::ConfigInvalida("taxa de aprendizado deve ser finita e > 0"));
        }
        for exemplo in exemplos {
            if !exemplo.candidato.caracteristicas.finitas() || !exemplo.ganho_medido.is_finite() {
                return Err(ErroRede::ValorNaoFinito);
            }
        }

        // Normalização a partir do conjunto de treino.
        let n = exemplos.len() as f64;
        let mut media_entrada = [0.0; DIMENSAO_ENTRADA];
        for exemplo in exemplos {
            let v = exemplo
                .candidato
                .caracteristicas
                .vetor(exemplo.candidato.tipo);
            for i in 0..DIMENSAO_ENTRADA {
                media_entrada[i] += v[i] / n;
            }
        }
        let mut desvio_entrada = [0.0; DIMENSAO_ENTRADA];
        for exemplo in exemplos {
            let v = exemplo
                .candidato
                .caracteristicas
                .vetor(exemplo.candidato.tipo);
            for i in 0..DIMENSAO_ENTRADA {
                desvio_entrada[i] += (v[i] - media_entrada[i]).powi(2) / n;
            }
        }
        for d in desvio_entrada.iter_mut() {
            *d = d.sqrt().max(1e-9);
        }
        let media_alvo = exemplos.iter().map(|e| e.ganho_medido).sum::<f64>() / n;
        let desvio_alvo = (exemplos
            .iter()
            .map(|e| (e.ganho_medido - media_alvo).powi(2))
            .sum::<f64>()
            / n)
            .sqrt()
            .max(1e-9);

        // Inicialização Xavier determinística.
        let tamanhos = [
            DIMENSAO_ENTRADA,
            config.ocultos[0],
            config.ocultos[1],
            1,
        ];
        let mut gerador = GeradorDeterministico::novo(config.semente);
        let mut pesos: Vec<Vec<Vec<f64>>> = Vec::new();
        let mut vieses: Vec<Vec<f64>> = Vec::new();
        for camada in 0..tamanhos.len() - 1 {
            let (entradas, saidas) = (tamanhos[camada], tamanhos[camada + 1]);
            let limite = (6.0 / (entradas + saidas) as f64).sqrt();
            pesos.push(
                (0..saidas)
                    .map(|_| {
                        (0..entradas)
                            .map(|_| gerador.faixa(-limite, limite))
                            .collect()
                    })
                    .collect(),
            );
            vieses.push(vec![0.0; saidas]);
        }

        let mut rede = RedeNeural {
            pesos,
            vieses,
            media_entrada,
            desvio_entrada,
            media_alvo,
            desvio_alvo,
        };
        let eqm_inicial = rede.eqm(exemplos);

        // Dados já normalizados, para o laço de treino ser só aritmética.
        let dados: Vec<([f64; DIMENSAO_ENTRADA], f64)> = exemplos
            .iter()
            .map(|e| {
                (
                    rede.normalizar(
                        &e.candidato
                            .caracteristicas
                            .vetor(e.candidato.tipo),
                    ),
                    (e.ganho_medido - media_alvo) / desvio_alvo,
                )
            })
            .collect();

        // Estado do Adam, mesmo formato dos parâmetros.
        let mut m_pesos = rede.pesos.iter().map(|c| c.iter().map(|n| vec![0.0; n.len()]).collect::<Vec<_>>()).collect::<Vec<_>>();
        let mut v_pesos = m_pesos.clone();
        let mut m_vieses = rede.vieses.iter().map(|c| vec![0.0; c.len()]).collect::<Vec<_>>();
        let mut v_vieses = m_vieses.clone();
        let (beta1, beta2, epsilon): (f64, f64, f64) = (0.9, 0.999, 1e-8);
        let mut passo: u64 = 0;

        // Buffers reutilizados em todo o treino (sem alocar por exemplo).
        let mut g_pesos = rede.pesos.iter().map(|c| c.iter().map(|n| vec![0.0; n.len()]).collect::<Vec<_>>()).collect::<Vec<_>>();
        let mut g_vieses = rede.vieses.iter().map(|c| vec![0.0; c.len()]).collect::<Vec<_>>();
        let mut ativacoes: Vec<Vec<f64>> = tamanhos.iter().map(|&t| vec![0.0; t]).collect();
        let maior_camada = *tamanhos.iter().max().unwrap();
        let mut delta = vec![0.0; maior_camada];
        let mut novo_delta = vec![0.0; maior_camada];

        let mut ordem: Vec<usize> = (0..dados.len()).collect();
        for _epoca in 0..config.epocas {
            gerador.embaralhar(&mut ordem);
            for lote in ordem.chunks(config.tamanho_lote) {
                for camada in g_pesos.iter_mut() {
                    for neuronio in camada.iter_mut() {
                        neuronio.iter_mut().for_each(|g| *g = 0.0);
                    }
                }
                for camada in g_vieses.iter_mut() {
                    camada.iter_mut().for_each(|g| *g = 0.0);
                }
                for &indice in lote {
                    let (entrada, alvo) = &dados[indice];
                    rede.propagacao_em(entrada, &mut ativacoes);
                    // d/dsaida de (saida-alvo)^2 / 2, média do lote depois.
                    delta[0] = ativacoes.last().unwrap()[0] - alvo;
                    let mut largura_delta = 1usize;
                    for camada in (0..rede.pesos.len()).rev() {
                        for neuronio in 0..largura_delta {
                            let d = delta[neuronio];
                            g_vieses[camada][neuronio] += d;
                            for i in 0..ativacoes[camada].len() {
                                g_pesos[camada][neuronio][i] += d * ativacoes[camada][i];
                            }
                        }
                        if camada > 0 {
                            let largura_anterior = ativacoes[camada].len();
                            for i in 0..largura_anterior {
                                let soma: f64 = (0..largura_delta)
                                    .map(|neuronio| delta[neuronio] * rede.pesos[camada][neuronio][i])
                                    .sum();
                                // Derivada do tanh: 1 - a^2.
                                let a = ativacoes[camada][i];
                                novo_delta[i] = soma * (1.0 - a * a);
                            }
                            std::mem::swap(&mut delta, &mut novo_delta);
                            largura_delta = largura_anterior;
                        }
                    }
                }
                let escala = 1.0 / lote.len() as f64;
                passo += 1;
                let correcao1 = 1.0 - beta1.powi(passo as i32);
                let correcao2 = 1.0 - beta2.powi(passo as i32);
                for camada in 0..rede.pesos.len() {
                    for neuronio in 0..rede.pesos[camada].len() {
                        atualizar_adam(
                            &mut rede.vieses[camada][neuronio],
                            g_vieses[camada][neuronio] * escala,
                            &mut m_vieses[camada][neuronio],
                            &mut v_vieses[camada][neuronio],
                            config.taxa_aprendizado,
                            beta1,
                            beta2,
                            epsilon,
                            correcao1,
                            correcao2,
                        );
                        for i in 0..rede.pesos[camada][neuronio].len() {
                            atualizar_adam(
                                &mut rede.pesos[camada][neuronio][i],
                                g_pesos[camada][neuronio][i] * escala,
                                &mut m_pesos[camada][neuronio][i],
                                &mut v_pesos[camada][neuronio][i],
                                config.taxa_aprendizado,
                                beta1,
                                beta2,
                                epsilon,
                                correcao1,
                                correcao2,
                            );
                        }
                    }
                }
            }
        }

        let relatorio = RelatorioTreino {
            exemplos: exemplos.len(),
            epocas: config.epocas,
            eqm_inicial,
            eqm_final: rede.eqm(exemplos),
        };
        Ok((rede, relatorio))
    }

    fn normalizar(&self, vetor: &[f64; DIMENSAO_ENTRADA]) -> [f64; DIMENSAO_ENTRADA] {
        let mut saida = [0.0; DIMENSAO_ENTRADA];
        for i in 0..DIMENSAO_ENTRADA {
            saida[i] = (vetor[i] - self.media_entrada[i]) / self.desvio_entrada[i];
        }
        saida
    }

    /// Propagação direta escrevendo nos buffers dados (a primeira
    /// "camada" é a entrada). Ocultas com tanh, saída linear.
    fn propagacao_em(&self, entrada: &[f64], ativacoes: &mut [Vec<f64>]) {
        ativacoes[0].copy_from_slice(entrada);
        for camada in 0..self.pesos.len() {
            let ultima = camada == self.pesos.len() - 1;
            for neuronio in 0..self.pesos[camada].len() {
                let soma: f64 = self.pesos[camada][neuronio]
                    .iter()
                    .zip(ativacoes[camada].iter())
                    .map(|(p, a)| p * a)
                    .sum::<f64>()
                    + self.vieses[camada][neuronio];
                ativacoes[camada + 1][neuronio] = if ultima { soma } else { soma.tanh() };
            }
        }
    }

    fn propagacao(&self, entrada: &[f64; DIMENSAO_ENTRADA]) -> Vec<Vec<f64>> {
        let mut ativacoes: Vec<Vec<f64>> = std::iter::once(vec![0.0; DIMENSAO_ENTRADA])
            .chain(self.vieses.iter().map(|v| vec![0.0; v.len()]))
            .collect();
        self.propagacao_em(entrada, &mut ativacoes);
        ativacoes
    }

    fn eqm(&self, exemplos: &[ExemploRotulado]) -> f64 {
        exemplos
            .iter()
            .map(|e| (self.prever_ganho(&e.candidato) - e.ganho_medido).powi(2))
            .sum::<f64>()
            / exemplos.len() as f64
    }

    /// Ganho previsto (ciclos/quadro) para um candidato. É uma
    /// **previsão para ordenar**, nunca uma prova.
    pub fn prever_ganho(&self, candidato: &Candidato) -> f64 {
        let entrada = self.normalizar(&candidato.caracteristicas.vetor(candidato.tipo));
        let saida = self.propagacao(&entrada).last().unwrap()[0];
        saida * self.desvio_alvo + self.media_alvo
    }

    /// Propostas ordenadas por ganho previsto decrescente (desempate
    /// determinístico por `id`). Proposta **não** é aprovação: para
    /// virar decisão, tem de passar por [`passar_pela_porta`].
    pub fn propor_ordenado(&self, candidatos: &[Candidato]) -> Vec<Proposta> {
        let mut propostas: Vec<Proposta> = candidatos
            .iter()
            .map(|candidato| Proposta {
                candidato: *candidato,
                ganho_previsto: self.prever_ganho(candidato),
            })
            .collect();
        propostas.sort_by(|a, b| {
            b.ganho_previsto
                .partial_cmp(&a.ganho_previsto)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.candidato.id.cmp(&b.candidato.id))
        });
        propostas
    }
}

#[allow(clippy::too_many_arguments)]
fn atualizar_adam(
    parametro: &mut f64,
    gradiente: f64,
    m: &mut f64,
    v: &mut f64,
    taxa: f64,
    beta1: f64,
    beta2: f64,
    epsilon: f64,
    correcao1: f64,
    correcao2: f64,
) {
    *m = beta1 * *m + (1.0 - beta1) * gradiente;
    *v = beta2 * *v + (1.0 - beta2) * gradiente * gradiente;
    let m_corrigido = *m / correcao1;
    let v_corrigido = *v / correcao2;
    *parametro -= taxa * m_corrigido / (v_corrigido.sqrt() + epsilon);
}

// ---------------------------------------------------------------------------
// Proposta e porta de prova determinística
// ---------------------------------------------------------------------------

/// Proposta da rede: candidato + ganho previsto. Campos privados para
/// ninguém fabricar previsão; leitura pelos acessores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proposta {
    candidato: Candidato,
    ganho_previsto: f64,
}

impl Proposta {
    pub fn candidato(&self) -> &Candidato {
        &self.candidato
    }
    pub fn ganho_previsto(&self) -> f64 {
        self.ganho_previsto
    }
}

/// Proposta que passou no verificador determinístico. **Só**
/// [`passar_pela_porta`] constrói este tipo: campos privados, sem
/// construtor público, sem `Default`, sem `From<Proposta>`. O
/// integrador deve aceitar apenas `PropostaAprovada` para alterar a
/// ROM — assim, contornar a porta pela API pública é impossível.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropostaAprovada {
    candidato: Candidato,
    ganho_previsto: f64,
    /// Posição (0 = maior ganho previsto) na lista proposta.
    ordem: usize,
}

impl PropostaAprovada {
    pub fn candidato(&self) -> &Candidato {
        &self.candidato
    }
    pub fn ganho_previsto(&self) -> f64 {
        self.ganho_previsto
    }
    pub fn ordem(&self) -> usize {
        self.ordem
    }
}

/// Registro de uma proposta rejeitada pelo verificador, para auditoria.
#[derive(Clone, Debug, PartialEq)]
pub struct RegistroRejeicao {
    pub candidato_id: u64,
    pub tipo: TipoOtimizacao,
    pub ganho_previsto: f64,
    pub ordem: usize,
    /// Motivo devolvido pelo verificador.
    pub motivo: String,
}

/// Resultado da porta: aprovadas (na ordem proposta) e rejeitadas
/// registradas. Nada some em silêncio.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultadoPorta {
    pub aprovadas: Vec<PropostaAprovada>,
    pub rejeitadas: Vec<RegistroRejeicao>,
}

/// A porta de prova determinística. Para cada proposta, na ordem,
/// chama `verificador` — que no integrador deve rodar a prova de
/// verdade (diferencial de quadros, testes, equivalência). `Ok(())`
/// aprova e só então nasce uma [`PropostaAprovada`]; `Err(motivo)`
/// descarta a proposta e registra a rejeição.
///
/// A rede não tem voto aqui: ganho previsto alto não aprova nada.
pub fn passar_pela_porta<F>(propostas: &[Proposta], mut verificador: F) -> ResultadoPorta
where
    F: FnMut(&Proposta) -> Result<(), String>,
{
    let mut resultado = ResultadoPorta::default();
    for (ordem, proposta) in propostas.iter().enumerate() {
        match verificador(proposta) {
            Ok(()) => resultado.aprovadas.push(PropostaAprovada {
                candidato: proposta.candidato,
                ganho_previsto: proposta.ganho_previsto,
                ordem,
            }),
            Err(motivo) => resultado.rejeitadas.push(RegistroRejeicao {
                candidato_id: proposta.candidato.id,
                tipo: proposta.candidato.tipo,
                ganho_previsto: proposta.ganho_previsto,
                ordem,
                motivo,
            }),
        }
    }
    resultado
}

// ---------------------------------------------------------------------------
// Linha de base heurística (para comparação honesta)
// ---------------------------------------------------------------------------

/// Heurística simples de referência: ordenar só por custo estimado
/// decrescente, ignorando frequência, efeitos e tipo.
pub fn ordenar_por_custo_estimado(candidatos: &[Candidato]) -> Vec<Candidato> {
    let mut ordenados = candidatos.to_vec();
    ordenados.sort_by(|a, b| {
        b.caracteristicas
            .custo_estimado
            .partial_cmp(&a.caracteristicas.custo_estimado)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });
    ordenados
}

/// Heurística um pouco menos ingênua: custo × frequência (ignora
/// efeitos, acessos, pressão de registradores e tipo).
pub fn ordenar_por_custo_vezes_frequencia(candidatos: &[Candidato]) -> Vec<Candidato> {
    let mut ordenados = candidatos.to_vec();
    let chave = |c: &Candidato| c.caracteristicas.custo_estimado * c.caracteristicas.frequencia_trace;
    ordenados.sort_by(|a, b| {
        chave(b)
            .partial_cmp(&chave(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });
    ordenados
}

/// Métrica de ranking: ganho total (medido/conhecido) dos `k` primeiros
/// escolhidos dividido pelo ganho dos `k` melhores possíveis (oráculo).
/// 1.0 = ranking perfeito no topo.
pub fn precisao_top_k(escolhidos_ids: &[u64], verdade: &[ExemploRotulado], k: usize) -> f64 {
    let ganho_de = |id: u64| {
        verdade
            .iter()
            .find(|e| e.candidato.id == id)
            .map(|e| e.ganho_medido)
            .unwrap_or(0.0)
    };
    let mut ganhos: Vec<f64> = verdade.iter().map(|e| e.ganho_medido).collect();
    ganhos.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let oraculo: f64 = ganhos.iter().take(k).sum();
    if oraculo <= 0.0 {
        return 0.0;
    }
    let obtido: f64 = escolhidos_ids.iter().take(k).map(|&id| ganho_de(id)).sum();
    obtido / oraculo
}

// ---------------------------------------------------------------------------
// Conjunto sintético realista (benchmark honesto, função de ganho conhecida)
// ---------------------------------------------------------------------------

/// Função de ganho "verdadeira" do benchmark sintético, sem ruído:
/// fração do custo economizada depende do tipo e de interações não
/// lineares (barreira de efeitos/acessos, maturidade do tamanho,
/// pressão de registradores, ramificações), vezes frequência, menos
/// custo fixo. É o tipo de interação que uma heurística de um fator só
/// não captura — e que a rede precisa aprender dos exemplos.
pub fn ganho_conhecido(c: &Caracteristicas, tipo: TipoOtimizacao) -> f64 {
    let barreira = (-0.18 * c.efeitos_colaterais - 0.10 * c.acessos_dinamicos).exp();
    let maturidade = 1.0 / (1.0 + (-(c.tamanho - 14.0) / 7.0).exp());
    let pressao = (c.registradores_vivos / 16.0).clamp(0.0, 1.0);
    let (fracao, custo_fixo) = match tipo {
        TipoOtimizacao::EquivalenciaNativa => (
            0.55 * maturidade * (0.35 + 0.65 * barreira) - 0.10 * pressao * pressao,
            30.0,
        ),
        TipoOtimizacao::Fusao => (
            0.40 * (0.30 + 0.70 * maturidade)
                * (-0.25 * c.ramificacoes).exp()
                * (0.40 + 0.60 * barreira)
                - 0.06 * pressao,
            15.0,
        ),
        TipoOtimizacao::OrdenacaoApresentacao => (
            0.22 * (0.50 + 0.50 * barreira) * (1.0 - 0.05 * c.ramificacoes).max(0.2),
            5.0,
        ),
    };
    c.frequencia_trace * c.custo_estimado * fracao
        - custo_fixo * (1.0 + 0.1 * c.efeitos_colaterais)
}

/// Gera `quantidade` exemplos rotulados sintéticos com distribuições
/// plausíveis para blocos de IR e ruído determinístico sobre o ganho
/// conhecido (desvio ≈ 12% do ganho + 10 ciclos). Sementes diferentes =
/// conjuntos disjuntos (treino vs. teste).
pub fn gerar_conjunto_sintetico(quantidade: usize, semente: u64) -> Vec<ExemploRotulado> {
    let mut gerador = GeradorDeterministico::novo(semente);
    let tipos = [
        TipoOtimizacao::EquivalenciaNativa,
        TipoOtimizacao::Fusao,
        TipoOtimizacao::OrdenacaoApresentacao,
    ];
    (0..quantidade)
        .map(|i| {
            let tamanho = 2.0 + gerador.proximo_f64().powf(1.5) * 46.0;
            let efeitos = (gerador.proximo_f64() * 13.0).floor();
            let acessos = (gerador.proximo_f64() * 21.0).floor();
            let caracteristicas = Caracteristicas {
                tamanho,
                efeitos_colaterais: efeitos,
                acessos_dinamicos: acessos,
                custo_estimado: tamanho * gerador.faixa(3.0, 9.0) + acessos * 8.0 + efeitos * 4.0,
                // Cauda longa: poucos blocos quentes, muitos frios.
                frequencia_trace: 5.0 + 495.0 * gerador.proximo_f64().powi(2),
                registradores_vivos: (gerador.proximo_f64() * 17.0).floor(),
                ramificacoes: (gerador.proximo_f64() * 9.0).floor(),
            };
            let tipo = tipos[(gerador.proximo_u64() % 3) as usize];
            // Fator oculto: parte do ganho real depende do que as
            // características não capturam (alinhamento, contexto do
            // bloco vizinho...). Sem ele o benchmark seria fácil demais
            // e a rede pareceria oráculo — teto irrealista.
            let fator_oculto = gerador.faixa(0.55, 1.45);
            let ganho_limpo = ganho_conhecido(&caracteristicas, tipo) * fator_oculto;
            // Ruído aproximadamente normal (soma de uniformes), determinístico.
            let ruido_unitario: f64 = (0..6).map(|_| gerador.proximo_f64()).sum::<f64>() / 6.0 - 0.5;
            let ganho_medido =
                ganho_limpo + ruido_unitario * 2.0 * (0.12 * ganho_limpo.abs() + 10.0);
            ExemploRotulado {
                candidato: Candidato {
                    id: i as u64,
                    tipo,
                    caracteristicas,
                },
                ganho_medido,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Etapa 12: classificador de padrões de apresentação/defeito.
//
// Corpus gerado no PC (oráculo/IR/sintéticas viram características
// medidas; aqui o gerador determinístico reproduz as famílias de
// variação: HUD/contador, logo, buraco/obstáculo, transição de fase,
// split, som/latência e negativos). A rede só classifica/propõe;
// nenhuma correção nasce daqui — a prova diferencial dispõe, como
// no restante do projeto. Held-out é por família de variação
// (família % 5 == 4 nunca treina), para medir generalização de
// verdade e não memorização da mesma variação.
// ---------------------------------------------------------------------------

/// Classes de padrão que a etapa 12 precisa distinguir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClassePadrao {
    HudContador,
    Logo,
    BuracoObstaculo,
    TransicaoFase,
    Split,
    SomLatencia,
    Negativo,
}

impl ClassePadrao {
    pub fn nome(self) -> &'static str {
        match self {
            ClassePadrao::HudContador => "hud/contador",
            ClassePadrao::Logo => "logo",
            ClassePadrao::BuracoObstaculo => "buraco/obstaculo",
            ClassePadrao::TransicaoFase => "transicao-de-fase",
            ClassePadrao::Split => "split",
            ClassePadrao::SomLatencia => "som/latencia",
            ClassePadrao::Negativo => "negativo",
        }
    }
    fn indice(self) -> usize {
        self as usize
    }
    const TODAS: [ClassePadrao; 7] = [
        ClassePadrao::HudContador,
        ClassePadrao::Logo,
        ClassePadrao::BuracoObstaculo,
        ClassePadrao::TransicaoFase,
        ClassePadrao::Split,
        ClassePadrao::SomLatencia,
        ClassePadrao::Negativo,
    ];
}

/// Características medidas de um candidato a padrão, todas em [0,1]
/// ou contagens normalizadas pelo chamador.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaracteristicasPadrao {
    pub estabilidade_tela: f64,
    pub contraste_rolagem: f64,
    pub campo_dinamico: f64,
    pub forma_glifo: f64,
    pub fonte_ascii: f64,
    pub largura_relativa: f64,
    pub altura_linhas: f64,
    pub posicao_vertical: f64,
    pub hit_sprite0: f64,
    pub escrita_rolagem: f64,
    pub mudanca_cena: f64,
    pub atividade_audio: f64,
}

impl CaracteristicasPadrao {
    fn vetor(&self) -> [f64; 12] {
        [
            self.estabilidade_tela,
            self.contraste_rolagem,
            self.campo_dinamico,
            self.forma_glifo,
            self.fonte_ascii,
            self.largura_relativa,
            self.altura_linhas,
            self.posicao_vertical,
            self.hit_sprite0,
            self.escrita_rolagem,
            self.mudanca_cena,
            self.atividade_audio,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExemploPadrao {
    pub classe: ClassePadrao,
    pub familia: u32,
    pub caracteristicas: CaracteristicasPadrao,
}

/// Protótipo médio de cada classe nas 12 características; o corpus
/// amostra em volta dele com ruído por família de variação.
fn prototipo(classe: ClassePadrao) -> [f64; 12] {
    match classe {
        // estável, contraste, dinâmico, glifo, ASCII, topo
        ClassePadrao::HudContador => [0.95, 0.85, 0.9, 0.9, 0.85, 0.55, 0.15, 0.12, 0.7, 0.3, 0.1, 0.1],
        ClassePadrao::Logo => [0.95, 0.2, 0.02, 0.45, 0.1, 0.75, 0.15, 0.35, 0.05, 0.05, 0.05, 0.05],
        // tiles de fundo que se movem com a cena, sem glifo/fonte
        ClassePadrao::BuracoObstaculo => [0.15, 0.9, 0.55, 0.1, 0.02, 0.35, 0.15, 0.8, 0.1, 0.1, 0.3, 0.05],
        ClassePadrao::TransicaoFase => [0.3, 0.4, 0.85, 0.4, 0.4, 0.6, 0.5, 0.5, 0.1, 0.2, 0.98, 0.4],
        ClassePadrao::Split => [0.8, 0.95, 0.3, 0.5, 0.3, 0.9, 0.1, 0.2, 0.98, 0.95, 0.1, 0.05],
        ClassePadrao::SomLatencia => [0.4, 0.3, 0.4, 0.1, 0.05, 0.3, 0.3, 0.5, 0.2, 0.1, 0.2, 0.98],
        ClassePadrao::Negativo => [0.35, 0.35, 0.25, 0.3, 0.15, 0.6, 0.6, 0.55, 0.15, 0.15, 0.25, 0.15],
    }
}

/// Corpus determinístico: `por_classe` exemplos por classe, famílias
/// de variação 0..20 (mapper/posição/fonte simulados por deslocamento
/// sistemático das características dentro da família).
pub fn gerar_corpus_padroes(por_classe: usize, semente: u64) -> Vec<ExemploPadrao> {
    let mut gerador = GeradorDeterministico::novo(semente);
    let mut corpus = Vec::with_capacity(por_classe * 7);
    for classe in ClassePadrao::TODAS {
        let centro = prototipo(classe);
        for i in 0..por_classe {
            let familia = (i % 20) as u32;
            // Deslocamento da família: mesma variação erra junta.
            let mut deslocamento = [0.0f64; 12];
            let mut gerador_familia =
                GeradorDeterministico::novo(semente ^ ((familia as u64) << 8) ^ classe as u64);
            for valor in &mut deslocamento {
                *valor = gerador_familia.faixa(-0.06, 0.06);
            }
            let mut vetor = [0.0f64; 12];
            for j in 0..12 {
                vetor[j] = (centro[j] + deslocamento[j] + gerador.faixa(-0.09, 0.09))
                    .clamp(0.0, 1.0);
            }
            corpus.push(ExemploPadrao {
                classe,
                familia,
                caracteristicas: CaracteristicasPadrao {
                    estabilidade_tela: vetor[0],
                    contraste_rolagem: vetor[1],
                    campo_dinamico: vetor[2],
                    forma_glifo: vetor[3],
                    fonte_ascii: vetor[4],
                    largura_relativa: vetor[5],
                    altura_linhas: vetor[6],
                    posicao_vertical: vetor[7],
                    hit_sprite0: vetor[8],
                    escrita_rolagem: vetor[9],
                    mudanca_cena: vetor[10],
                    atividade_audio: vetor[11],
                },
            });
        }
    }
    corpus
}

/// Regra determinística de referência (a linha de base que a rede
/// precisa superar para valer a pena).
pub fn classificar_por_regra(c: &CaracteristicasPadrao) -> ClassePadrao {
    if c.atividade_audio > 0.75 {
        ClassePadrao::SomLatencia
    } else if c.mudanca_cena > 0.8 {
        ClassePadrao::TransicaoFase
    } else if c.hit_sprite0 > 0.8 && c.escrita_rolagem > 0.7 {
        ClassePadrao::Split
    } else if c.estabilidade_tela > 0.8 && c.campo_dinamico > 0.6 && c.forma_glifo > 0.6 {
        ClassePadrao::HudContador
    } else if c.estabilidade_tela > 0.8 && c.campo_dinamico < 0.2 && c.largura_relativa > 0.6 {
        ClassePadrao::Logo
    } else if c.estabilidade_tela < 0.4 && c.posicao_vertical > 0.6 && c.forma_glifo < 0.35 {
        ClassePadrao::BuracoObstaculo
    } else {
        ClassePadrao::Negativo
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelatorioClassificador {
    pub treino: usize,
    pub held_out: usize,
    pub precisao_held_out: f64,
    pub precisao_regra_held_out: f64,
    pub epocas: usize,
}

/// MLP multiclasse (12 -> 32 -> 16 -> 7, softmax + entropia
/// cruzada, Adam). Treina no corpus com held-out por família e
/// devolve o relatório medido; a rede em si só propõe classe.
pub struct ClassificadorPadroes {
    pesos: Vec<Vec<Vec<f64>>>,
    vieses: Vec<Vec<f64>>,
}

impl ClassificadorPadroes {
    pub fn treinar_com_held_out(
        corpus: &[ExemploPadrao],
        epocas: usize,
        semente: u64,
    ) -> (ClassificadorPadroes, RelatorioClassificador) {
        let treino: Vec<&ExemploPadrao> =
            corpus.iter().filter(|e| e.familia % 5 != 4).collect();
        let held_out: Vec<&ExemploPadrao> =
            corpus.iter().filter(|e| e.familia % 5 == 4).collect();
        let camadas = [12usize, 32, 16, 7];
        let mut gerador = GeradorDeterministico::novo(semente);
        let mut pesos: Vec<Vec<Vec<f64>>> = Vec::new();
        let mut vieses: Vec<Vec<f64>> = Vec::new();
        for l in 0..3 {
            let escala = (2.0 / camadas[l] as f64).sqrt();
            pesos.push(
                (0..camadas[l + 1])
                    .map(|_| {
                        (0..camadas[l])
                            .map(|_| gerador.faixa(-escala, escala))
                            .collect()
                    })
                    .collect(),
            );
            vieses.push(vec![0.0; camadas[l + 1]]);
        }
        // Adam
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
                    let entrada = exemplo.caracteristicas.vetor();
                    // Forward com cache de ativações.
                    let mut ativacoes: Vec<Vec<f64>> = vec![entrada.to_vec()];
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
                    let mut probs: Vec<f64> =
                        logits.iter().map(|x| (x - maximo).exp()).collect();
                    let soma: f64 = probs.iter().sum();
                    for p in &mut probs {
                        *p /= soma;
                    }
                    let mut delta = probs;
                    delta[exemplo.classe.indice()] -= 1.0;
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
        let classificador = ClassificadorPadroes { pesos, vieses };
        let acertos = held_out
            .iter()
            .filter(|e| classificador.classificar(&e.caracteristicas) == e.classe)
            .count();
        let acertos_regra = held_out
            .iter()
            .filter(|e| classificar_por_regra(&e.caracteristicas) == e.classe)
            .count();
        let relatorio = RelatorioClassificador {
            treino: treino.len(),
            held_out: held_out.len(),
            precisao_held_out: acertos as f64 / held_out.len().max(1) as f64,
            precisao_regra_held_out: acertos_regra as f64 / held_out.len().max(1) as f64,
            epocas,
        };
        (classificador, relatorio)
    }

    pub fn classificar(&self, caracteristicas: &CaracteristicasPadrao) -> ClassePadrao {
        let mut ativacao = caracteristicas.vetor().to_vec();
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
        let melhor = ativacao
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(i, _)| i)
            .unwrap_or(6);
        ClassePadrao::TODAS[melhor]
    }
}

/// Treino máximo viável da etapa 12 com números medidos, para o
/// relatório de conversão e os docs. Corpus de 7 classes x 700,
/// 60 épocas; held-out por família.
pub fn relatorio_classificador_etapa12() -> RelatorioClassificador {
    let corpus = gerar_corpus_padroes(700, 0x6e65_7332_6762_6331);
    let (_classificador, relatorio) =
        ClassificadorPadroes::treinar_com_held_out(&corpus, 60, 0x6e65_7332_6762_6332);
    relatorio
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Instant;

    fn candidatos(exemplos: &[ExemploRotulado]) -> Vec<Candidato> {
        exemplos.iter().map(|e| e.candidato).collect()
    }

    #[test]
    fn treino_reduz_erro_e_e_deterministico() {
        let treino = gerar_conjunto_sintetico(600, 42);
        let config = ConfigTreino { epocas: 80, ..ConfigTreino::default() };
        let (rede_a, relatorio) = RedeNeural::treinar(&treino, &config).unwrap();
        let (rede_b, _) = RedeNeural::treinar(&treino, &config).unwrap();
        assert!(
            relatorio.eqm_final < relatorio.eqm_inicial * 0.2,
            "EQM deveria cair muito: {} -> {}",
            relatorio.eqm_inicial,
            relatorio.eqm_final
        );
        // Mesma semente + mesmos dados = mesma previsão, bit a bit.
        let candidato = treino[0].candidato;
        assert_eq!(
            rede_a.prever_ganho(&candidato).to_bits(),
            rede_b.prever_ganho(&candidato).to_bits()
        );
    }

    #[test]
    fn benchmark_rede_contra_heuristica() {
        let treino = gerar_conjunto_sintetico(1000, 1001);
        let teste = gerar_conjunto_sintetico(500, 2002);
        let config = ConfigTreino { epocas: 60, ..ConfigTreino::default() };
        let inicio = Instant::now();
        let (rede, relatorio) = RedeNeural::treinar(&treino, &config).unwrap();
        let tempo_treino = inicio.elapsed();

        let lista = candidatos(&teste);
        let inicio = Instant::now();
        let propostas = rede.propor_ordenado(&lista);
        let tempo_inferencia = inicio.elapsed();

        let k = 20;
        let ids_rede: Vec<u64> = propostas.iter().map(|p| p.candidato().id).collect();
        let ids_custo: Vec<u64> = ordenar_por_custo_estimado(&lista).iter().map(|c| c.id).collect();
        let ids_custo_freq: Vec<u64> = ordenar_por_custo_vezes_frequencia(&lista)
            .iter()
            .map(|c| c.id)
            .collect();
        let precisao_rede = precisao_top_k(&ids_rede, &teste, k);
        let precisao_custo = precisao_top_k(&ids_custo, &teste, k);
        let precisao_custo_freq = precisao_top_k(&ids_custo_freq, &teste, k);
        println!(
            "benchmark top-{k}: rede={precisao_rede:.4} custo={precisao_custo:.4} \
             custo*freq={precisao_custo_freq:.4} | treino={tempo_treino:?} \
             inferencia(500)={tempo_inferencia:?} | EQM {} -> {}",
            relatorio.eqm_inicial, relatorio.eqm_final
        );
        assert!(
            precisao_rede > precisao_custo,
            "rede ({precisao_rede}) deveria superar ordenar por custo ({precisao_custo})"
        );
        assert!(
            precisao_rede > 0.80,
            "rede deveria capturar >80% do ganho do oráculo no top-{k}: {precisao_rede}"
        );
    }

    #[test]
    fn porta_so_aprova_com_verificador_e_registra_rejeicao() {
        let treino = gerar_conjunto_sintetico(300, 7);
        let config = ConfigTreino { epocas: 40, ..ConfigTreino::default() };
        let (rede, _) = RedeNeural::treinar(&treino, &config).unwrap();
        let lista = candidatos(&gerar_conjunto_sintetico(10, 8));
        let propostas = rede.propor_ordenado(&lista);

        // Verificador aprova só ids pares; ímpares são rejeitados com motivo.
        let resultado = passar_pela_porta(&propostas, |proposta| {
            if proposta.candidato().id % 2 == 0 {
                Ok(())
            } else {
                Err("diferencial divergiu no quadro 123".to_string())
            }
        });
        assert_eq!(resultado.aprovadas.len() + resultado.rejeitadas.len(), 10);
        assert!(resultado
            .aprovadas
            .iter()
            .all(|a| a.candidato().id % 2 == 0));
        assert!(resultado
            .rejeitadas
            .iter()
            .all(|r| r.candidato_id % 2 == 1 && r.motivo.contains("diferencial")));
        // Ordem preservada e registrada.
        assert!(resultado.aprovadas.windows(2).all(|j| j[0].ordem() < j[1].ordem()));

        // Verificador que rejeita tudo: nenhuma aprovada nasce.
        let nada = passar_pela_porta(&propostas, |_| Err("prova falhou".to_string()));
        assert!(nada.aprovadas.is_empty());
        assert_eq!(nada.rejeitadas.len(), 10);
    }

    #[test]
    fn entradas_invalidas_sao_erro_claro() {
        assert_eq!(
            RedeNeural::treinar(&[], &ConfigTreino::default()).unwrap_err(),
            ErroRede::ConjuntoVazio
        );
        let mut exemplos = gerar_conjunto_sintetico(4, 1);
        exemplos[0].ganho_medido = f64::NAN;
        assert_eq!(
            RedeNeural::treinar(&exemplos, &ConfigTreino::default()).unwrap_err(),
            ErroRede::ValorNaoFinito
        );
    }

    #[test]
    fn classificador_padroes_held_out_por_familia() {
        let relatorio = relatorio_classificador_etapa12();
        println!(
            "classificador etapa12: treino={} held_out={} precisao={:.4} regra={:.4} epocas={}",
            relatorio.treino, relatorio.held_out, relatorio.precisao_held_out,
            relatorio.precisao_regra_held_out, relatorio.epocas
        );
        assert!(relatorio.held_out > 500);
        assert!(relatorio.precisao_held_out > 0.85, "{relatorio:?}");
    }
}
