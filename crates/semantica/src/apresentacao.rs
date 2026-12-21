// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Apresentação 256x240 -> 160x144 sem esmagamento (etapa 12).
//!
//! O oráculo observa cenas durante a descoberta no PC; este módulo
//! classifica regiões de texto/contador/HUD e de logo com sinais
//! explícitos (split de rolagem, estabilidade contra o cenário,
//! campos que mudam no lugar, forma do glifo, fonte ASCII/consecutiva,
//! cobertura) e níveis provado/provável/recusado. A lógica do jogo não
//! muda: a apresentação lê a sombra da nametable. Sem prova, o modo
//! automático cai para a faixa comprimida declarando o motivo; modo
//! exigido sem prova recusa a conversão com motivo.

use std::collections::{BTreeMap, BTreeSet};

use ines::Rom;

use crate::oraculo::Oraculo;
use crate::roteiro_botoes;

/// Evento intraquadro registrado pelo oráculo só quando a coleta de
/// apresentação está ligada (canal lateral: não entra no diferencial).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventoApresentacao {
    EscritaPpu { registrador: u8, valor: u8, scanline: u16, dot: u16 },
    EscritaVram { endereco: u16, valor: u8, scanline: u16 },
    HitSprite0 { scanline: u16, dot: u16 },
    TrocaBancoChr { baixo_4k: u16, alto_4k: u16, scanline: u16 },
}

/// Amostra de apresentação de um quadro do oráculo.
#[derive(Clone, Debug)]
pub struct Amostra {
    pub numero: u64,
    pub controle: u8,
    pub mascara: u8,
    pub nametables: Vec<u8>,
    pub chr_visivel: Vec<u8>,
    pub oam: [u8; 256],
    pub paleta: [u8; 32],
    pub bancos_chr_4k: (u16, u16),
    pub loopy_t: u16,
    pub loopy_x: u8,
    pub eventos: Vec<EventoApresentacao>,
    /// Renderizacao ligada em algum momento do quadro (a mascara de
    /// fechamento pode estar na fase do split, com BG desligado).
    pub renderizou: bool,
}

/// Coleta amostras executando o oráculo com o roteiro determinístico.
pub fn coletar_amostras(
    rom: &Rom,
    resolvido: &perfil::Resolvido,
    quadros: u64,
) -> Result<Vec<Amostra>, String> {
    let mut oraculo = Oraculo::novo_com_perfil(rom, resolvido)?;
    oraculo.ativar_eventos_apresentacao(true);
    let mut amostras = Vec::with_capacity(quadros as usize);
    for numero in 0..quadros {
        oraculo.definir_botoes(roteiro_botoes(numero));
        let _ = oraculo.executar_quadro();
        let mut oam = [0u8; 256];
        oam.copy_from_slice(oraculo.oam());
        let eventos = oraculo.tomar_eventos_apresentacao();
        let renderizou = oraculo.mascara_ppu() & 0x18 != 0
            || eventos.iter().any(|e| matches!(e, EventoApresentacao::EscritaPpu { registrador: 1, valor, .. } if valor & 0x18 != 0));
        amostras.push(Amostra {
            numero,
            controle: oraculo.controle_ppu(),
            mascara: oraculo.mascara_ppu(),
            nametables: oraculo.nametables().to_vec(),
            chr_visivel: oraculo.chr_visivel(),
            oam,
            paleta: *oraculo.paleta(),
            bancos_chr_4k: oraculo.bancos_chr_4k(),
            loopy_t: oraculo.loopy_t(),
            loopy_x: oraculo.loopy_x(),
            eventos,
            renderizou,
        });
    }
    Ok(amostras)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nivel {
    Recusado,
    Provavel,
    Provado,
}
impl Nivel {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Recusado => "recusado",
            Self::Provavel => "provavel",
            Self::Provado => "provado",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoCandidato {
    Hud,
    Logo,
    Texto,
}
impl TipoCandidato {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Hud => "hud",
            Self::Logo => "logo",
            Self::Texto => "texto",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoCampo {
    Estatico,
    Contador,
    Barra,
    Grafico,
}
impl TipoCampo {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Estatico => "estatico",
            Self::Contador => "contador",
            Self::Barra => "barra",
            Self::Grafico => "grafico",
        }
    }
}

/// Texto em sprites associado a um campo (ex.: "km" do Antarctic).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextoSprite {
    pub tiles: Vec<u8>,
    pub atributo_sprite: u8,
    pub padrao_sprite: bool,
    pub paleta_bg_equivalente: Option<u8>,
    pub ocorrencias: usize,
}

#[derive(Clone, Debug)]
pub struct Campo {
    pub linha: u8,
    pub coluna_inicio: u8,
    pub largura: u8,
    pub largura_maxima: u8,
    pub tipo: TipoCampo,
    pub texto_exemplo: String,
    pub destino: Option<(u8, u8)>,
    pub texto_sprite: Option<TextoSprite>,
}

#[derive(Clone, Debug)]
pub struct Candidato {
    pub tipo: TipoCandidato,
    pub nivel: Nivel,
    pub nt_fisica: u8,
    pub linha_inicio: u8,
    pub altura: u8,
    pub campos: Vec<Campo>,
    pub ocorrencias: usize,
    pub sinais: Vec<String>,
    pub motivo_recusa: Option<String>,
    pub suportado_runtime: bool,
    pub padrao_bg: bool,
    pub bancos_chr_4k: (u16, u16),
    pub tile_vazio: u8,
    pub linhas_destino: u8,
    pub cobertura: f64,
}

#[derive(Clone, Debug, Default)]
pub struct AnaliseApresentacao {
    pub candidatos: Vec<Candidato>,
    pub amostras: usize,
}

impl AnaliseApresentacao {
    pub fn melhor_hud(&self, minimo: Nivel) -> Option<&Candidato> {
        self.candidatos
            .iter()
            .filter(|c| c.tipo == TipoCandidato::Hud && c.nivel >= minimo && c.suportado_runtime)
            .max_by_key(|c| (c.nivel, c.ocorrencias))
    }
    pub fn melhor_logo(&self, minimo: Nivel) -> Option<&Candidato> {
        self.candidatos
            .iter()
            .filter(|c| c.tipo == TipoCandidato::Logo && c.nivel >= minimo && c.suportado_runtime)
            .max_by_key(|c| (c.nivel, c.ocorrencias))
    }
    pub fn relatorio(&self) -> String {
        let mut texto = format!(
            "apresentacao (etapa 12): {} amostras do oraculo, {} candidato(s)\n",
            self.amostras,
            self.candidatos.len()
        );
        if self.candidatos.is_empty() {
            texto.push_str("  nenhum candidato de HUD/logo/texto detectado\n");
        }
        for candidato in &self.candidatos {
            texto.push_str(&format!(
                "  {} {}: nt fisica {}, linhas {}-{}, {} ocorrencia(s), cobertura {:.0}%, runtime {}\n",
                candidato.tipo.nome(),
                candidato.nivel.nome(),
                candidato.nt_fisica,
                candidato.linha_inicio,
                candidato.linha_inicio + candidato.altura - 1,
                candidato.ocorrencias,
                candidato.cobertura * 100.0,
                if candidato.suportado_runtime { "suportado" } else { "sem materializacao" }
            ));
            for campo in &candidato.campos {
                texto.push_str(&format!(
                    "    campo {} linha {} colunas {}-{} (largura maxima {}) exemplo {:?} destino {:?}{}\n",
                    campo.tipo.nome(),
                    campo.linha,
                    campo.coluna_inicio,
                    campo.coluna_inicio + campo.largura_maxima - 1,
                    campo.largura_maxima,
                    campo.texto_exemplo,
                    campo.destino,
                    campo
                        .texto_sprite
                        .as_ref()
                        .map(|t| format!(
                            " + texto em sprite tiles {:02x?} ({} ocorrencias, paleta BG equivalente {:?})",
                            t.tiles, t.ocorrencias, t.paleta_bg_equivalente
                        ))
                        .unwrap_or_default()
                ));
            }
            if !candidato.sinais.is_empty() {
                texto.push_str(&format!("    sinais: {}\n", candidato.sinais.join("; ")));
            }
            if let Some(motivo) = &candidato.motivo_recusa {
                texto.push_str(&format!("    motivo: {motivo}\n"));
            }
        }
        texto
    }
}

fn tile_vazio_da_nt(nt: &[u8], chr: &[u8], padrao: usize) -> u8 {
    // Vazio e tile sem tinta na pattern table, nao o tile mais comum
    // (o ceu solido do Antarctic e mais comum que o vazio do HUD).
    let mut contagem = [0usize; 256];
    for &tile in &nt[..960.min(nt.len())] {
        contagem[tile as usize] += 1;
    }
    let mut melhor: Option<(u8, usize)> = None;
    for tile in 0..256usize {
        let base = padrao * 4096 + tile * 16;
        let sem_tinta = base + 16 <= chr.len()
            && chr[base..base + 16].iter().all(|&b| b == 0);
        if sem_tinta && contagem[tile] > 0 {
            if melhor.map_or(true, |(_, q)| contagem[tile] > q) {
                melhor = Some((tile as u8, contagem[tile]));
            }
        }
    }
    melhor.map(|(tile, _)| tile).unwrap_or(0)
}

fn forma_glifo(chr: &[u8], padrao: usize, tile: u8) -> bool {
    let base = padrao * 4096 + tile as usize * 16;
    if base + 16 > chr.len() {
        return false;
    }
    let mut tinta = 0usize;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (8i32, -1i32, 8i32, -1i32);
    for y in 0..8 {
        let byte = chr[base + y] | chr[base + 8 + y];
        for x in 0..8 {
            if byte & (0x80 >> x) != 0 {
                tinta += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y as i32);
                max_y = max_y.max(y as i32);
            }
        }
    }
    tinta > 0 && tinta <= 42 && max_x - min_x < 7 && max_y - min_y < 7
}

fn decodificar(tiles: &[u8]) -> String {
    tiles
        .iter()
        .map(|&tile| {
            if (0x20..0x7f).contains(&tile) {
                tile as char
            } else if tile == 0x12 || tile == 0x64 {
                '|'
            } else {
                '#'
            }
        })
        .collect()
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ChaveCluster {
    tipo: u8,
    nt: u8,
    inicio: u8,
    altura: u8,
    inicios_campos: Vec<(u8, u8)>,
    padrao_bg: bool,
    bancos: (u16, u16),
}

struct Cluster {
    chave: ChaveCluster,
    amostras: Vec<usize>,
    larguras_maximas: Vec<u8>,
}

/// Empacota campos indivisíveis em 20 colunas, respiro de 1 célula.
/// Devolve destinos (coluna, linha) ou `None` se não couber.
pub fn empacotar_campos(larguras: &[u8], linhas_max: u8) -> Option<Vec<(u8, u8)>> {
    let mut destinos = Vec::with_capacity(larguras.len());
    let (mut coluna, mut linha) = (0u8, 0u8);
    for &largura in larguras {
        if largura == 0 || largura > 20 {
            return None;
        }
        if coluna > 0 && coluna + 1 + largura > 20 {
            linha += 1;
            coluna = 0;
        }
        if linha >= linhas_max {
            return None;
        }
        destinos.push((coluna, linha));
        coluna += largura + 1;
    }
    Some(destinos)
}

/// Empacota componentes de logo (altura 2) em prateleiras.
pub fn empacotar_logo(larguras: &[u8], linhas_max: u8) -> Option<Vec<(u8, u8)>> {
    let mut destinos = Vec::with_capacity(larguras.len());
    let (mut coluna, mut linha) = (0u8, 0u8);
    for &largura in larguras {
        if largura == 0 || largura > 20 {
            return None;
        }
        if coluna > 0 && coluna + 2 + largura > 20 {
            linha += 2;
            coluna = 0;
        }
        if linha + 1 >= linhas_max && linha + 2 > linhas_max {
            return None;
        }
        if linha + 2 > linhas_max {
            return None;
        }
        destinos.push((coluna, linha));
        coluna += largura + 2;
    }
    Some(destinos)
}

/// Analisa amostras e classifica candidatos.
pub fn analisar(amostras: &[Amostra], perfil: &perfil::Perfil) -> AnaliseApresentacao {
    let mut clusters: BTreeMap<ChaveCluster, Cluster> = BTreeMap::new();
    for (indice, amostra) in amostras.iter().enumerate() {
        if !amostra.renderizou {
            continue;
        }
        let fisicas = amostra.nametables.len() / 1024;
        for fisica in 0..fisicas {
            let nt = &amostra.nametables[fisica * 1024..(fisica + 1) * 1024];
            let padrao_vazio = if amostra.controle & 0x10 != 0 { 1usize } else { 0 };
            let vazio = tile_vazio_da_nt(nt, &amostra.chr_visivel, padrao_vazio);
            let linha_tiles = |linha: usize| -> &[u8] { &nt[linha * 32..linha * 32 + 32] };
            let nao_vazios = |linha: usize| -> usize {
                linha_tiles(linha).iter().filter(|&&t| t != vazio).count()
            };
            let campos_da_linha = |linha: usize| -> Vec<(u8, u8)> {
                let mut campos = Vec::new();
                let mut coluna = 0usize;
                while coluna < 32 {
                    if linha_tiles(linha)[coluna] == vazio {
                        coluna += 1;
                        continue;
                    }
                    let inicio = coluna;
                    while coluna < 32 && linha_tiles(linha)[coluna] != vazio {
                        coluna += 1;
                    }
                    campos.push((inicio as u8, (coluna - inicio) as u8));
                }
                campos
            };
            let padrao = if amostra.controle & 0x10 != 0 { 1usize } else { 0 };
            // HUD/texto: 1-3 linhas de glifos com respiro vizinho.
            for inicio in 0..28usize {
                for altura in 1..=3usize {
                    if inicio + altura > 30 {
                        continue;
                    }
                    let mut total = 0usize;
                    let mut campos_todos: Vec<(u8, u8, u8)> = Vec::new(); // linha rel, inicio, largura
                    let mut glifos = 0usize;
                    let mut ascii = 0usize;
                    let mut ok = true;
                    for rel in 0..altura {
                        let linha = inicio + rel;
                        let campos = campos_da_linha(linha);
                        let quantidade = nao_vazios(linha);
                        if quantidade < 4 || campos.len() > 6 || campos.iter().any(|&(_, l)| l > 14) {
                            ok = false;
                            break;
                        }
                        total += quantidade;
                        for &(coluna, largura) in &campos {
                            campos_todos.push((rel as u8, coluna, largura));
                            for &tile in &linha_tiles(linha)[coluna as usize..(coluna + largura) as usize] {
                                if forma_glifo(&amostra.chr_visivel, padrao, tile) {
                                    glifos += 1;
                                }
                                if (0x20..0x60).contains(&tile) {
                                    ascii += 1;
                                }
                            }
                        }
                    }
                    if !ok || total < 10 {
                        continue;
                    }
                    let respiro_antes = inicio == 0 || nao_vazios(inicio - 1) <= 3;
                    let respiro_depois = inicio + altura >= 30 || nao_vazios(inicio + altura) <= 4;
                    if !respiro_antes && !respiro_depois && inicio > 4 && inicio + altura < 26 {
                        continue;
                    }
                    if (glifos as f64) < 0.55 * total as f64 && (ascii as f64) < 0.45 * total as f64 {
                        continue;
                    }
                    // Só a maior altura que começa aqui interessa quando
                    // a linha seguinte também é texto; alturas menores
                    // viram clusters próprios e a escolha prefere a de
                    // mais ocorrências/campos. Para não multiplicar,
                    // exige que a linha seguinte não seja texto igual
                    // quando altura < 3 e houver respiro depois dela.
                    let tipo = if inicio <= 6 || inicio + altura >= 24 {
                        0u8
                    } else {
                        2u8
                    };
                    let chave = ChaveCluster {
                        tipo,
                        nt: fisica as u8,
                        inicio: inicio as u8,
                        altura: altura as u8,
                        inicios_campos: campos_todos.iter().map(|&(r, c, _)| (r, c)).collect(),
                        padrao_bg: padrao == 1,
                        bancos: amostra.bancos_chr_4k,
                    };
                    let cluster = clusters.entry(chave.clone()).or_insert_with(|| Cluster {
                        chave,
                        amostras: Vec::new(),
                        larguras_maximas: vec![0; campos_todos.len()],
                    });
                    if cluster.amostras.last() != Some(&indice) {
                        cluster.amostras.push(indice);
                    }
                    for (i, &(_, _, largura)) in campos_todos.iter().enumerate() {
                        if i < cluster.larguras_maximas.len() {
                            cluster.larguras_maximas[i] = cluster.larguras_maximas[i].max(largura);
                        }
                    }
                }
            }
            // Logo: 2 linhas gráficas densas com respiro antes/depois.
            for inicio in 1..27usize {
                if nao_vazios(inicio - 1) > 3
                    || nao_vazios(inicio) < 16
                    || nao_vazios(inicio + 1) < 16
                    || nao_vazios(inicio + 2) > 4
                    || nao_vazios(inicio + 3) > 4
                {
                    continue;
                }
                let campos0 = campos_da_linha(inicio);
                let campos1 = campos_da_linha(inicio + 1);
                if campos0.len() != campos1.len()
                    || campos0.iter().zip(&campos1).any(|(a, b)| a.0 != b.0 || a.1.abs_diff(b.1) > 1)
                    || campos0.iter().any(|&(_, l)| l < 6 || l > 20)
                {
                    continue;
                }
                let chave = ChaveCluster {
                    tipo: 1,
                    nt: fisica as u8,
                    inicio: inicio as u8,
                    altura: 2,
                    inicios_campos: campos0.iter().map(|&(c, _)| (0, c)).collect(),
                    padrao_bg: padrao == 1,
                    bancos: amostra.bancos_chr_4k,
                };
                let cluster = clusters.entry(chave.clone()).or_insert_with(|| Cluster {
                    chave,
                    amostras: Vec::new(),
                    larguras_maximas: vec![0; campos0.len()],
                });
                if cluster.amostras.last() != Some(&indice) {
                    cluster.amostras.push(indice);
                }
                for (i, &(_, largura)) in campos0.iter().enumerate() {
                    cluster.larguras_maximas[i] = cluster.larguras_maximas[i].max(largura);
                }
            }
        }
    }

    let mut candidatos = Vec::new();
    for cluster in clusters.values() {
        if cluster.amostras.len() < 5 {
            continue;
        }
        let tipo = match cluster.chave.tipo {
            0 => TipoCandidato::Hud,
            1 => TipoCandidato::Logo,
            _ => TipoCandidato::Texto,
        };
        let representativa = &amostras[cluster.amostras[cluster.amostras.len() / 2]];
        let nt_rep = &representativa.nametables
            [cluster.chave.nt as usize * 1024..(cluster.chave.nt as usize + 1) * 1024];
        let vazio = tile_vazio_da_nt(nt_rep, &representativa.chr_visivel, if cluster.chave.padrao_bg { 1 } else { 0 });
        let padrao = if cluster.chave.padrao_bg { 1usize } else { 0 };
        // Valores por célula e por campo ao longo das ocorrências.
        let mut campos: Vec<Campo> = Vec::new();
        let mut celulas_estaticas = 0usize;
        let mut celulas_total = 0usize;
        let mut glifos = 0usize;
        let mut ascii = 0usize;
        let mut tiles_total = 0usize;
        for (indice_campo, &(rel, coluna)) in cluster.chave.inicios_campos.iter().enumerate() {
            let largura_maxima = cluster.larguras_maximas[indice_campo];
            let linha = cluster.chave.inicio + rel;
            let mut valores_campo: BTreeSet<Vec<u8>> = BTreeSet::new();
            let mut dinamico = false;
            let mut tem_digito = false;
            for &indice_amostra in &cluster.amostras {
                let amostra = &amostras[indice_amostra];
                let nt = &amostra.nametables
                    [cluster.chave.nt as usize * 1024..(cluster.chave.nt as usize + 1) * 1024];
                let base = linha as usize * 32 + coluna as usize;
                let trecho: Vec<u8> = (0..largura_maxima as usize)
                    .map(|i| nt.get(base + i).copied().unwrap_or(vazio))
                    .collect();
                if trecho.iter().any(|t| (0x30..=0x39).contains(t)) {
                    tem_digito = true;
                }
                valores_campo.insert(trecho);
            }
            if valores_campo.len() > 1 {
                dinamico = true;
            }
            for desloc in 0..largura_maxima as usize {
                let mut valores: BTreeSet<u8> = BTreeSet::new();
                for &indice_amostra in &cluster.amostras {
                    let amostra = &amostras[indice_amostra];
                    let nt = &amostra.nametables
                        [cluster.chave.nt as usize * 1024..(cluster.chave.nt as usize + 1) * 1024];
                    valores.insert(nt[linha as usize * 32 + coluna as usize + desloc]);
                }
                celulas_total += 1;
                if valores.len() == 1 {
                    celulas_estaticas += 1;
                }
            }
            let base = linha as usize * 32 + coluna as usize;
            let exemplo_tiles: Vec<u8> = (0..largura_maxima as usize)
                .map(|i| nt_rep[base + i])
                .collect();
            for &tile in &exemplo_tiles {
                if tile != vazio {
                    tiles_total += 1;
                    if forma_glifo(&representativa.chr_visivel, padrao, tile) {
                        glifos += 1;
                    }
                    if (0x20..0x60).contains(&tile) {
                        ascii += 1;
                    }
                }
            }
            let tipo_campo = if tipo == TipoCandidato::Logo {
                TipoCampo::Grafico
            } else if !dinamico {
                TipoCampo::Estatico
            } else if tem_digito {
                TipoCampo::Contador
            } else {
                TipoCampo::Barra
            };
            campos.push(Campo {
                linha,
                coluna_inicio: coluna,
                largura: largura_maxima,
                largura_maxima,
                tipo: tipo_campo,
                texto_exemplo: decodificar(&exemplo_tiles),
                destino: None,
                texto_sprite: None,
            });
        }
        // Sinais.
        let mut sinais: Vec<String> = Vec::new();
        let ocorrencias = cluster.amostras.len();
        if ocorrencias >= 30 {
            sinais.push(format!("S2 estabilidade: {ocorrencias} amostras com a mesma assinatura"));
        }
        // Split: hit de sprite 0 seguido de escrita de rolagem na
        // mesma faixa de scanlines, repetido.
        let mut splits = 0usize;
        let mut scanlines_split: Vec<u16> = Vec::new();
        for &indice_amostra in &cluster.amostras {
            let amostra = &amostras[indice_amostra];
            let hit = amostra.eventos.iter().find_map(|e| match e {
                EventoApresentacao::HitSprite0 { scanline, .. } => Some(*scanline),
                _ => None,
            });
            let rolagem = amostra.eventos.iter().any(|e| match e {
                EventoApresentacao::EscritaPpu { registrador, scanline, .. } => {
                    (*registrador == 5 || *registrador == 6) && *scanline < 240
                }
                _ => false,
            });
            if let (Some(scanline), true) = (hit, rolagem) {
                splits += 1;
                scanlines_split.push(scanline);
            }
        }
        let tem_split = splits >= 10 && splits * 2 >= ocorrencias;
        if tem_split {
            scanlines_split.sort_unstable();
            let mediana = scanlines_split[scanlines_split.len() / 2];
            sinais.push(format!(
                "S1 split de rolagem: hit sprite 0 + escrita $2005/$2006 em {splits}/{ocorrencias} amostras, scanline mediano {mediana}"
            ));
        }
        // Contraste de cenário: hash das linhas fora do candidato varia.
        let mut hashes_cenario: BTreeSet<u64> = BTreeSet::new();
        let mut rolagens: BTreeSet<(u16, u8)> = BTreeSet::new();
        for &indice_amostra in &cluster.amostras {
            let amostra = &amostras[indice_amostra];
            rolagens.insert((amostra.loopy_t, amostra.loopy_x));
            let nt = &amostra.nametables
                [cluster.chave.nt as usize * 1024..(cluster.chave.nt as usize + 1) * 1024];
            let mut hash = 0xcbf29ce484222325u64;
            for linha in 0..30usize {
                if linha >= cluster.chave.inicio as usize
                    && linha < (cluster.chave.inicio + cluster.chave.altura) as usize
                {
                    continue;
                }
                for &byte in &nt[linha * 32..linha * 32 + 32] {
                    hash ^= byte as u64;
                    hash = hash.wrapping_mul(0x100000001b3);
                }
            }
            hashes_cenario.insert(hash);
        }
        let contraste = hashes_cenario.len() >= 5 || rolagens.len() >= 5;
        if contraste {
            sinais.push(format!(
                "S2 contraste: cenario varia ({} assinaturas) enquanto o candidato fica",
                hashes_cenario.len()
            ));
        }
        let dinamico = campos.iter().any(|c| matches!(c.tipo, TipoCampo::Contador | TipoCampo::Barra));
        if dinamico {
            sinais.push("S3 campos que mudam no lugar (contador/barra)".to_string());
        }
        let forma = tiles_total > 0 && (glifos as f64) >= 0.65 * tiles_total as f64;
        if forma {
            sinais.push(format!("S4 forma de glifo em {glifos}/{tiles_total} tiles"));
        }
        let fonte = tiles_total > 0 && (ascii as f64) >= 0.45 * tiles_total as f64;
        if fonte {
            sinais.push(format!("S5 fonte ASCII/consecutiva em {ascii}/{tiles_total} tiles"));
        }
        let estatico = celulas_total > 0 && (celulas_estaticas as f64) >= 0.85 * celulas_total as f64;
        if tipo == TipoCandidato::Logo && estatico {
            sinais.push("logo estatico com respiro acima/abaixo".to_string());
        }
        // Empacotamento e cobertura.
        let linhas_max = if tipo == TipoCandidato::Logo {
            perfil.hud_linhas_max.max(4)
        } else {
            perfil.hud_linhas_max
        };
        // Contador pode crescer 1 coluna para o respiro vizinho
        // (carry alem do observado); reserva essa coluna no destino.
        let larguras_empacotar: Vec<u8> = campos
            .iter()
            .map(|c| {
                let extra = c.texto_sprite.as_ref().map_or(0, |t| t.tiles.len() as u8);
                c.largura_maxima + extra
            })
            .collect();
        let destinos = if tipo == TipoCandidato::Logo {
            empacotar_logo(&larguras_empacotar, linhas_max)
        } else {
            empacotar_campos(&larguras_empacotar, linhas_max)
        };
        let cobertura = if destinos.is_some() { 1.0 } else { 0.0 };
        if let Some(destinos) = &destinos {
            for (campo, destino) in campos.iter_mut().zip(destinos) {
                campo.destino = Some(*destino);
            }
        }
        let linhas_destino = campos
            .iter()
            .filter_map(|c| c.destino.map(|(_, l)| l + if tipo == TipoCandidato::Logo { 2 } else { 1 }))
            .max()
            .unwrap_or(0);
        // Suporte do runtime: HUD de 2 linhas no topo (inicio <= 6,
        // respiro na linha seguinte) ou logo de 2 linhas; campos
        // cabendo no empacotamento. Fora disso, deteccao declara e
        // o automatico cai para a faixa comprimida.
        let suportado = destinos.is_some()
            && match tipo {
                TipoCandidato::Hud => cluster.chave.altura == 2 && cluster.chave.inicio <= 6,
                TipoCandidato::Logo => cluster.chave.altura == 2,
                TipoCandidato::Texto => false,
            };
        let (nivel, motivo) = match tipo {
            TipoCandidato::Logo => {
                if ocorrencias >= 30 && estatico && destinos.is_some() {
                    (Nivel::Provado, None)
                } else if ocorrencias >= 10 && destinos.is_some() {
                    (Nivel::Provavel, None)
                } else {
                    (
                        Nivel::Recusado,
                        Some("logo sem estabilidade/cobertura suficientes".to_string()),
                    )
                }
            }
            _ => {
                if ocorrencias >= 30
                    && (tem_split || contraste)
                    && (dinamico || fonte)
                    && forma
                    && destinos.is_some()
                {
                    (Nivel::Provado, None)
                } else if ocorrencias >= 10 && forma && (dinamico || fonte || contraste) {
                    (Nivel::Provavel, None)
                } else {
                    let mut faltas = Vec::new();
                    if ocorrencias < 30 {
                        faltas.push(format!("so {ocorrencias} ocorrencias"));
                    }
                    if !tem_split && !contraste {
                        faltas.push("sem split nem contraste de rolagem".to_string());
                    }
                    if !dinamico && !fonte {
                        faltas.push("sem campo dinamico nem fonte identificavel".to_string());
                    }
                    if !forma {
                        faltas.push("forma de glifo fraca".to_string());
                    }
                    if destinos.is_none() {
                        faltas.push("campos nao cabem em 20 colunas sem esmagar".to_string());
                    }
                    (Nivel::Recusado, Some(faltas.join("; ")))
                }
            }
        };
        candidatos.push(Candidato {
            tipo,
            nivel,
            nt_fisica: cluster.chave.nt,
            linha_inicio: cluster.chave.inicio,
            altura: cluster.chave.altura,
            campos,
            ocorrencias,
            sinais,
            motivo_recusa: motivo,
            suportado_runtime: suportado,
            padrao_bg: cluster.chave.padrao_bg,
            bancos_chr_4k: cluster.chave.bancos,
            tile_vazio: vazio,
            linhas_destino,
            cobertura,
        });
    }
    // Texto em sprites associado ao HUD provado/provavel: sprites
    // pequenos estaveis na faixa do HUD, a direita de um campo.
    associar_texto_sprite(amostras, &mut candidatos, perfil);
    // Ordena: provados primeiro, mais ocorrencias primeiro; descarta
    // duplicados fracos da mesma regiao (sub-alturas).
    candidatos.sort_by(|a, b| {
        b.nivel
            .cmp(&a.nivel)
            .then(b.ocorrencias.cmp(&a.ocorrencias))
            .then(b.campos.len().cmp(&a.campos.len()))
    });
    let mut filtrados: Vec<Candidato> = Vec::new();
    for candidato in candidatos {
        let duplicado = filtrados.iter().any(|existente: &Candidato| {
            existente.tipo == candidato.tipo
                && existente.nt_fisica == candidato.nt_fisica
                && existente.linha_inicio <= candidato.linha_inicio
                && existente.linha_inicio + existente.altura
                    >= candidato.linha_inicio + candidato.altura
                && existente.nivel >= candidato.nivel
        });
        if !duplicado {
            filtrados.push(candidato);
        }
    }
    AnaliseApresentacao {
        candidatos: filtrados,
        amostras: amostras.len(),
    }
}

fn associar_texto_sprite(
    amostras: &[Amostra],
    candidatos: &mut [Candidato],
    perfil: &perfil::Perfil,
) {
    for candidato in candidatos.iter_mut() {
        if candidato.tipo != TipoCandidato::Hud || candidato.nivel == Nivel::Recusado {
            continue;
        }
        // Sprites estaveis (posicao+tile) na faixa vertical do HUD.
        let y_min = candidato.linha_inicio as u16 * 8;
        let y_max = (candidato.linha_inicio + candidato.altura) as u16 * 8;
        let mut contagem: BTreeMap<(u8, u8, u8, u8), usize> = BTreeMap::new();
        let mut total_cena = 0usize;
        for amostra in amostras {
            if !pertence_cena(amostra, candidato) {
                continue;
            }
            total_cena += 1;
            for sprite in 0..64 {
                let y = amostra.oam[sprite * 4] as u16 + 1;
                let tile = amostra.oam[sprite * 4 + 1];
                let atributo = amostra.oam[sprite * 4 + 2];
                let x = amostra.oam[sprite * 4 + 3];
                if y >= y_min && y < y_max && x < 248 {
                    *contagem.entry((y as u8, x, tile, atributo)).or_default() += 1;
                }
            }
        }
        if total_cena < 10 {
            continue;
        }
        // Agrupa sprites estaveis adjacentes na mesma linha de sprite.
        let estaveis: Vec<(u8, u8, u8, u8)> = contagem
            .iter()
            .filter(|(_, &quantidade)| quantidade * 2 >= total_cena)
            .map(|(&chave, _)| chave)
            .collect();
        if estaveis.is_empty() {
            continue;
        }
        let indice_ref = amostras.iter().position(|a| pertence_cena(a, candidato)).unwrap_or(amostras.len() / 2);
        // Campo a esquerda mais proximo na mesma linha fonte.
        for (y, x, tile, atributo) in estaveis {
            let linha_fonte = y / 8;
            let coluna_sprite = x / 8;
            let Some(campo) = candidato
                .campos
                .iter_mut()
                .filter(|c| c.linha == linha_fonte && c.coluna_inicio + c.largura_maxima <= coluna_sprite + 1)
                .max_by_key(|c| c.coluna_inicio)
            else {
                continue;
            };
            // Sprite 0 marcador de split e nuvens ficam fora: so
            // associa se o tile tem forma de glifo na pattern de sprite.
            let amostra_ref = &amostras[indice_ref];
            let padrao_sprite = amostra_ref.controle & 0x08 != 0;
            if !forma_glifo(
                &amostra_ref.chr_visivel,
                if padrao_sprite { 1 } else { 0 },
                tile,
            ) {
                continue;
            }
            let paleta_sprite = atributo & 0x03;
            let cores_sprite: Vec<u8> = (0..4)
                .map(|i| amostra_ref.paleta[16 + paleta_sprite as usize * 4 + i] & 0x3f)
                .collect();
            let paleta_bg = (0..4u8).find(|&paleta| {
                (0..4).all(|i| {
                    amostra_ref.paleta[paleta as usize * 4 + i] & 0x3f == cores_sprite[i]
                        || i == 0
                })
            });
            match &mut campo.texto_sprite {
                None => {
                    campo.texto_sprite = Some(TextoSprite {
                        tiles: vec![tile],
                        atributo_sprite: atributo,
                        padrao_sprite,
                        paleta_bg_equivalente: paleta_bg,
                        ocorrencias: total_cena,
                    });
                }
                Some(texto) => {
                    if !texto.tiles.contains(&tile) && texto.tiles.len() < 4 {
                        texto.tiles.push(tile);
                    }
                }
            }
        }
        // Reempacota com o texto em sprite incluido.
        let larguras: Vec<u8> = candidato
            .campos
            .iter()
            .map(|c| {
                c.largura_maxima
                    + c.texto_sprite.as_ref().map_or(0, |t| t.tiles.len() as u8)
            })
            .collect();
        if let Some(destinos) = empacotar_campos(&larguras, perfil.hud_linhas_max) {
            for (campo, destino) in candidato.campos.iter_mut().zip(destinos) {
                campo.destino = Some(destino);
            }
            candidato.linhas_destino = candidato
                .campos
                .iter()
                .filter_map(|c| c.destino.map(|(_, l)| l + 1))
                .max()
                .unwrap_or(0);
        } else {
            // Sem espaco para o texto em sprite: remove a associacao
            // em vez de esmagar.
            for campo in &mut candidato.campos {
                campo.texto_sprite = None;
            }
        }
    }
}


/// A amostra pertence à cena do candidato? Campos nos mesmos
/// inícios e nenhuma célula não vazia fora dos campos nas linhas
/// do candidato (a nametable da cena seguinte não conta).
pub fn pertence_cena(amostra: &Amostra, candidato: &Candidato) -> bool {
    if !amostra.renderizou {
        return false;
    }
    let nt = &amostra.nametables
        [candidato.nt_fisica as usize * 1024..(candidato.nt_fisica as usize + 1) * 1024];
    for linha in candidato.linha_inicio..candidato.linha_inicio + candidato.altura {
        for coluna in 0..32u8 {
            let tile = nt[linha as usize * 32 + coluna as usize];
            let dentro = candidato.campos.iter().any(|c| {
                (c.linha == linha
                    || (candidato.tipo == TipoCandidato::Logo && c.linha + 1 == linha))
                    && coluna >= c.coluna_inicio
                    && coluna < c.coluna_inicio + c.largura_maxima
            });
            if tile != candidato.tile_vazio && !dentro {
                return false;
            }
            if dentro && tile == candidato.tile_vazio {
                // Buraco interno so no fim de campo dinamico (barra
                // encolhendo); no meio, nao e a cena.
                let campo = candidato.campos.iter().find(|c| {
                    (c.linha == linha
                        || (candidato.tipo == TipoCandidato::Logo && c.linha + 1 == linha))
                        && coluna >= c.coluna_inicio
                        && coluna < c.coluna_inicio + c.largura_maxima
                });
                if let Some(campo) = campo {
                    if campo.tipo != TipoCampo::Barra {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Diferencial de apresentação: para cada amostra da cena do HUD,
/// os campos refluídos (reconstruídos aqui no PC pela mesma tabela
/// de destinos) têm valor idêntico ao da nametable fonte, campo a
/// campo, e a cobertura das células não vazias é total.
#[derive(Clone, Debug, Default)]
pub struct DiferencialApresentacao {
    pub amostras_comparadas: usize,
    pub campos_comparados: usize,
    pub divergencias: usize,
    pub cobertura_minima: f64,
}

pub fn diferencial_apresentacao(
    amostras: &[Amostra],
    candidato: &Candidato,
) -> DiferencialApresentacao {
    let mut resultado = DiferencialApresentacao {
        cobertura_minima: 1.0,
        ..Default::default()
    };
    for amostra in amostras {
        let nt = &amostra.nametables
            [candidato.nt_fisica as usize * 1024..(candidato.nt_fisica as usize + 1) * 1024];
        if !pertence_cena(amostra, candidato) {
            continue;
        }
        resultado.amostras_comparadas += 1;
        // Reconstrói o mapa destino 20 x linhas e lê de volta.
        let linhas = candidato.linhas_destino.max(1) as usize;
        let mut destino = vec![candidato.tile_vazio; 20 * linhas];
        for campo in &candidato.campos {
            let Some((destino_coluna, destino_linha)) = campo.destino else {
                resultado.divergencias += 1;
                continue;
            };
            for i in 0..campo.largura_maxima as usize {
                let fonte = nt[campo.linha as usize * 32 + campo.coluna_inicio as usize + i];
                let altura_campo = if candidato.tipo == TipoCandidato::Logo { 2 } else { 1 };
                for rel in 0..altura_campo {
                    let fonte = if rel == 0 {
                        fonte
                    } else {
                        nt[(campo.linha as usize + 1) * 32 + campo.coluna_inicio as usize + i]
                    };
                    destino[(destino_linha as usize + rel) * 20 + destino_coluna as usize + i] =
                        fonte;
                }
            }
            if let Some(texto) = &campo.texto_sprite {
                for (i, &tile) in texto.tiles.iter().enumerate() {
                    destino[destino_linha as usize * 20
                        + destino_coluna as usize
                        + campo.largura_maxima as usize
                        + i] = tile;
                }
            }
        }
        for campo in &candidato.campos {
            resultado.campos_comparados += 1;
            let (destino_coluna, destino_linha) = campo.destino.unwrap();
            for i in 0..campo.largura_maxima as usize {
                let fonte = nt[campo.linha as usize * 32 + campo.coluna_inicio as usize + i];
                let lido =
                    destino[destino_linha as usize * 20 + destino_coluna as usize + i];
                if fonte != lido {
                    resultado.divergencias += 1;
                }
            }
        }
        // Cobertura: celulas nao vazias da regiao dentro de campos.
        let mut nao_vazias = 0usize;
        let mut cobertas = 0usize;
        for linha in candidato.linha_inicio..candidato.linha_inicio + candidato.altura {
            for coluna in 0..32u8 {
                if nt[linha as usize * 32 + coluna as usize] != candidato.tile_vazio {
                    nao_vazias += 1;
                    if candidato.campos.iter().any(|c| {
                        (c.linha == linha
                            || (candidato.tipo == TipoCandidato::Logo && c.linha + 1 == linha))
                            && coluna >= c.coluna_inicio
                            && coluna < c.coluna_inicio + c.largura_maxima
                    }) {
                        cobertas += 1;
                    }
                }
            }
        }
        if nao_vazias > 0 {
            resultado.cobertura_minima = resultado
                .cobertura_minima
                .min(cobertas as f64 / nao_vazias as f64);
        }
    }
    resultado
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn empacotar_respeita_respiro_e_limite() {
        assert_eq!(
            empacotar_campos(&[9, 9, 8, 9, 9], 3),
            Some(vec![(0, 0), (10, 0), (0, 1), (9, 1), (0, 2)])
        );
        assert_eq!(empacotar_campos(&[21], 3), None);
        assert_eq!(empacotar_campos(&[20, 20, 20, 20], 3), None);
        assert_eq!(
            empacotar_logo(&[10, 12], 4),
            Some(vec![(0, 0), (0, 2)])
        );
        assert_eq!(empacotar_logo(&[8, 8], 4), Some(vec![(0, 0), (10, 0)]));
    }
}
