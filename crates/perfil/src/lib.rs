// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Perfis de configuração da máquina semântica (etapas 9 e 12).
//!
//! Uma configuração de ROM pode não funcionar em outra: espelhamento
//! que a placa manda contra o cabeçalho, política de tela, tick de som,
//! pacing. O perfil é o que torna a máquina genérica sem espalhar
//! exceções pelo código: cada decisão é um dado nomeado, com origem
//! declarada, resolvido no PC em tempo de compilação. Nada de perfil é
//! interpretado na ROM gerada — o rebaixador recebe valores finais e
//! emite constantes, então perfil não custa desempenho no GBC.
//!
//! Precedência, da menor para a maior:
//!   padrão genérico → perfil do mapper → perfil do jogo (CRC32)
//!   → perfil escolhido pelo usuário (nome embutido ou arquivo)
//!   → ajustes manuais `--ajuste chave=valor` da CLI/GUI.
//!
//! Formato de arquivo `.perfil`: texto simples, uma decisão por linha,
//! `chave = valor`, `#` comenta. Sem dependência nova. Chave ou valor
//! inválido é erro claro em pt-BR, com número da linha. Ver
//! `docs/perfis.md`.

use ines::{Espelhamento, Rom};

/// CRC32 (PRG+CHR) das variantes conhecidas do Antarctic Adventure:
/// a japonesa catalogada e a tradução que Gabriel usa. A placa
/// KONAMI-NROM-128 usa espelhamento vertical mesmo quando o cabeçalho
/// da tradução diz horizontal — isso agora é dado do perfil do jogo,
/// não exceção escondida no oráculo nem no gerador.
pub const CRC_ANTARCTIC: [u32; 2] = [0x163e_ccae, 0x3602_4195];

pub fn crc32(partes: &[&[u8]]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for parte in partes {
        for &byte in *parte {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
    }
    !crc
}

/// Identidade do ROM para perfil de jogo: CRC32 de PRG+CHR.
pub fn crc_rom(rom: &Rom) -> u32 {
    crc32(&[&rom.prg, &rom.chr])
}

/// Política de adaptação 256×240 → 160×144.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoliticaTela {
    /// Faixa comprimida em Window (HUD/logo) + janela da pista.
    /// É a política implementada e medida hoje.
    FaixaWindow,
    /// Corte direto da janela visível. Reconhecida no formato, ainda
    /// sem materialização no runtime: pedir é erro claro, não silêncio.
    Corte,
    /// Câmera seguindo o sprite principal. Idem: futura, declarada.
    Camera,
}

impl PoliticaTela {
    pub fn nome(self) -> &'static str {
        match self {
            Self::FaixaWindow => "faixa-window",
            Self::Corte => "corte",
            Self::Camera => "camera",
        }
    }
    pub fn implementada(self) -> bool {
        matches!(self, Self::FaixaWindow)
    }
}

/// Espelhamento de nametables: seguir o cabeçalho ou forçar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EspelhamentoPerfil {
    Cabecalho,
    Horizontal,
    Vertical,
    QuatroTelas,
}

impl EspelhamentoPerfil {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Cabecalho => "cabecalho",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::QuatroTelas => "quatro-telas",
        }
    }
    pub fn resolver(self, rom: &Rom) -> Espelhamento {
        match self {
            Self::Cabecalho => rom.cabecalho.espelhamento,
            Self::Horizontal => Espelhamento::Horizontal,
            Self::Vertical => Espelhamento::Vertical,
            Self::QuatroTelas => Espelhamento::QuatroTelas,
        }
    }
}

/// Tick do driver de som desacoplado da lógica (etapa 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickAudio {
    /// Liga só se a análise da IR provar o padrão; senão, tick por
    /// quadro de lógica como no original. Comportamento de hoje.
    Automatico,
    /// Exige a prova; sem ela, a conversão recusa com o motivo.
    Ligado,
    /// Nunca desacopla: andamento acompanha a lógica.
    Desligado,
}

impl TickAudio {
    pub fn nome(self) -> &'static str {
        match self {
            Self::Automatico => "automatico",
            Self::Ligado => "ligado",
            Self::Desligado => "desligado",
        }
    }
}


/// Modo de apresentação do HUD/texto (etapa 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModoHud { Automatico, Refluxo, Compacto, FaixaComprimida, Desligado }
impl ModoHud {
    pub fn nome(self) -> &'static str { match self { Self::Automatico=>"automatico", Self::Refluxo=>"refluxo", Self::Compacto=>"compacto", Self::FaixaComprimida=>"faixa-comprimida", Self::Desligado=>"desligado" } }
    pub fn exigido(self) -> bool { matches!(self, Self::Refluxo|Self::Compacto) }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FonteHud { Original, PropriaSeProvada, Propria }
impl FonteHud { pub fn nome(self)->&'static str{match self{Self::Original=>"original",Self::PropriaSeProvada=>"propria-se-provada",Self::Propria=>"propria"}} }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosicaoHud { Original, Topo, Base }
impl PosicaoHud { pub fn nome(self)->&'static str{match self{Self::Original=>"original",Self::Topo=>"topo",Self::Base=>"base"}} }
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConfiancaMinima { Provavel, Provado }
impl ConfiancaMinima { pub fn nome(self)->&'static str{match self{Self::Provavel=>"provavel",Self::Provado=>"provado"}} }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModoLogo { Automatico, Recompor, Comprimido, Original }
impl ModoLogo { pub fn nome(self)->&'static str{match self{Self::Automatico=>"automatico",Self::Recompor=>"recompor",Self::Comprimido=>"comprimido",Self::Original=>"original"}} }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextoTelaCheia { Nao, Refluxo }
impl TextoTelaCheia { pub fn nome(self)->&'static str{match self{Self::Nao=>"nao",Self::Refluxo=>"refluxo"}} }

/// Politica de cor NES -> RGB555 do GBC (etapa 13). A tabela e gerada
/// no PC e entra na ROM como constante: custo zero em tempo de jogo.
/// O NES nao tem um RGB unico (o 2C02 gera video composto); a
/// referencia declarada e a paleta classica do 2C02 (ver
/// docs/apresentacao-grafica.md). Gabriel relatou cores incorretas no
/// CGB-001 real com a tabela das etapas ate a 12: matizes errados
/// (azul $12 roxo, amarelo $38 esverdeado), branco em 29/31 e nenhuma
/// compensacao do LCD reflexivo, que lava a cor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoliticaPaleta {
    /// Padrao: pre-compensa o LCD do GBC (inversa do modelo de
    /// lavagem usado por emuladores) para a cor vista no hardware
    /// real chegar perto da referencia NES. No emulador sem
    /// simulacao de LCD ela parece saturada demais: e de proposito.
    VivaLcd,
    /// RGB555 mais proximo da referencia, sem compensacao: fiel num
    /// monitor/emulador, lavada no LCD real.
    Fiel,
    /// Tabela das etapas ate a 12, byte a byte, como saida de
    /// emergencia e prova de nao-regressao.
    Legada,
}
impl PoliticaPaleta {
    pub fn nome(self) -> &'static str {
        match self {
            Self::VivaLcd => "viva-lcd",
            Self::Fiel => "fiel",
            Self::Legada => "legada",
        }
    }
}

/// Campo manual de HUD declarado no perfil (etapa 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CampoManual { pub linha: u8, pub coluna_inicio: u8, pub coluna_fim: u8, pub destino_coluna: u8, pub destino_linha: u8 }
impl CampoManual {
    pub fn texto(self)->String{format!("linha={} colunas={}-{} destino={},{}",self.linha,self.coluna_inicio,self.coluna_fim,self.destino_coluna,self.destino_linha)}
    pub fn analisar(valor:&str)->Result<Self,String>{
        let mut linha=None; let mut colunas=None; let mut destino=None;
        for parte in valor.split_whitespace() {
            let (chave,v)=parte.split_once('=').ok_or_else(||format!("apresentacao.hud_campo invalido: {valor} (use linha=3 colunas=2-10 destino=0,0)"))?;
            match chave {
                "linha"=>linha=Some(v.parse::<u8>().map_err(|_|"linha do hud_campo invalida".to_string())?),
                "colunas"=>{let (a,b)=v.split_once('-').ok_or_else(||"colunas do hud_campo invalidas".to_string())?;colunas=Some((a.parse::<u8>().map_err(|_|"coluna inicial invalida".to_string())?,b.parse::<u8>().map_err(|_|"coluna final invalida".to_string())?));}
                "destino"=>{let (a,b)=v.split_once(',').ok_or_else(||"destino do hud_campo invalido".to_string())?;destino=Some((a.parse::<u8>().map_err(|_|"destino coluna invalido".to_string())?,b.parse::<u8>().map_err(|_|"destino linha invalido".to_string())?));}
                outro=>return Err(format!("apresentacao.hud_campo: chave desconhecida {outro}")),
            }
        }
        let linha=linha.ok_or("apresentacao.hud_campo sem linha")?;
        let (coluna_inicio,coluna_fim)=colunas.ok_or("apresentacao.hud_campo sem colunas")?;
        let (destino_coluna,destino_linha)=destino.ok_or("apresentacao.hud_campo sem destino")?;
        if linha>=30||coluna_inicio>coluna_fim||coluna_fim>=32||destino_coluna>=20||destino_linha>=6 {
            return Err(format!("apresentacao.hud_campo fora da faixa: {valor}"));
        }
        Ok(Self{linha,coluna_inicio,coluna_fim,destino_coluna,destino_linha})
    }
}

/// Perfil parcial: uma camada só declara o que muda. `None` = herda
/// da camada anterior.
/// Frentes da rede neural do currículo (etapas 14-15), ligáveis uma
/// a uma no perfil: as 7 da etapa 14 + 6 novas da etapa 15
/// (`rede.ilegais`, `rede.mapper_irq`, `rede.camera_jogador`,
/// `rede.audio_detalhe`, `rede.sram_bateria`, `rede.especiais`).
/// Todas desligadas por padrão: a rede propõe, a prova dispõe, e
/// nenhuma frente entra na conversão sem ganhar medido. Ligar uma
/// frente nova nunca recusa a conversão: classificar não é
/// materializar (ver docs/rede-neural-curriculo.md).
pub const FRENTES_REDE: [&str; 13] = [
    "codigo_dado", "saltos", "flags", "hram", "rotinas", "camera_hud", "audio",
    "ilegais", "mapper_irq", "camera_jogador", "audio_detalhe", "sram_bateria",
    "especiais",
];

/// Chave estática `rede.<frente>` por índice em FRENTES_REDE.
pub const CHAVES_REDE: [&str; 13] = [
    "rede.codigo_dado", "rede.saltos", "rede.flags", "rede.hram",
    "rede.rotinas", "rede.camera_hud", "rede.audio", "rede.ilegais",
    "rede.mapper_irq", "rede.camera_jogador", "rede.audio_detalhe",
    "rede.sram_bateria", "rede.especiais",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerfilParcial {
    pub nome: Option<String>,
    pub espelhamento: Option<EspelhamentoPerfil>,
    pub politica_tela: Option<PoliticaTela>,
    pub faixa_hud: Option<bool>,
    pub hud: Option<ModoHud>,
    pub hud_fonte: Option<FonteHud>,
    pub hud_linhas_max: Option<u8>,
    pub hud_posicao: Option<PosicaoHud>,
    pub hud_confianca_minima: Option<ConfiancaMinima>,
    pub logo: Option<ModoLogo>,
    pub texto_tela_cheia: Option<TextoTelaCheia>,
    pub paleta: Option<PoliticaPaleta>,
    pub hud_campos: Vec<CampoManual>,
    pub quadros_apresentacao: Option<u64>,
    pub tick_audio: Option<TickAudio>,
    pub teto_fila_nmi: Option<u8>,
    pub teto_ticks_audio: Option<u8>,
    pub rede_neural: Option<bool>,
    pub frentes_rede: [Option<bool>; 13],
    pub quadros_trace: Option<u64>,
    pub limites: Vec<String>,
}

/// Perfil resolvido: todas as decisões finais, prontas para o
/// rebaixador virar constantes na ROM.
#[derive(Clone, Debug, PartialEq)]
pub struct Perfil {
    pub nome: String,
    pub espelhamento: EspelhamentoPerfil,
    pub politica_tela: PoliticaTela,
    pub faixa_hud: bool,
    pub hud: ModoHud,
    pub hud_fonte: FonteHud,
    pub hud_linhas_max: u8,
    pub hud_posicao: PosicaoHud,
    pub hud_confianca_minima: ConfiancaMinima,
    pub logo: ModoLogo,
    pub texto_tela_cheia: TextoTelaCheia,
    pub paleta: PoliticaPaleta,
    pub hud_campos: Vec<CampoManual>,
    pub quadros_apresentacao: Option<u64>,
    pub tick_audio: TickAudio,
    pub teto_fila_nmi: u8,
    pub teto_ticks_audio: u8,
    /// Rede neural local ranqueia candidatos de otimizacao no PC
    /// (etapa 10); desligada por padrao ate provar ganho real.
    pub rede_neural: bool,
    /// Frentes do currículo ligadas (ver FRENTES_REDE).
    pub frentes_rede: [bool; 13],
    pub quadros_trace: u64,
    pub limites: Vec<String>,
}

impl Default for Perfil {
    /// Padrão genérico: exatamente o comportamento de hoje sem perfil
    /// informado (teto de fila 32 da etapa 5, teto de ticks 3,
    /// trace de 1.800 quadros, tick automático, faixa Window).
    fn default() -> Self {
        Self {
            nome: "generico".to_string(),
            espelhamento: EspelhamentoPerfil::Cabecalho,
            politica_tela: PoliticaTela::FaixaWindow,
            faixa_hud: true,
            hud: ModoHud::Automatico,
            hud_fonte: FonteHud::Original,
            hud_linhas_max: 3,
            hud_posicao: PosicaoHud::Original,
            hud_confianca_minima: ConfiancaMinima::Provado,
            logo: ModoLogo::Automatico,
            texto_tela_cheia: TextoTelaCheia::Nao,
            paleta: PoliticaPaleta::VivaLcd,
            hud_campos: Vec::new(),
            quadros_apresentacao: None,
            tick_audio: TickAudio::Automatico,
            teto_fila_nmi: 32,
            teto_ticks_audio: 3,
            rede_neural: false,
            frentes_rede: [false; 13],
            quadros_trace: 1800,
            limites: Vec::new(),
        }
    }
}

/// Uma decisão resolvida e de onde ela veio, para o relatório.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decisao {
    pub chave: &'static str,
    pub valor: String,
    pub origem: String,
}

/// Resultado da resolução: perfil final + trilha de origens.
#[derive(Clone, Debug)]
pub struct Resolvido {
    pub perfil: Perfil,
    pub crc: u32,
    pub camadas: Vec<String>,
    pub decisoes: Vec<Decisao>,
}

impl Resolvido {
    /// Bloco de relatório: qual perfil, quais camadas, e a origem de
    /// cada decisão. É o que a conversão declara ao usuário.
    pub fn relatorio(&self) -> String {
        let mut texto = format!(
            "perfil de configuracao: {} (CRC32 PRG+CHR {:08X}; camadas: {})",
            self.perfil.nome,
            self.crc,
            self.camadas.join(" -> ")
        );
        for decisao in &self.decisoes {
            texto.push_str(&format!(
                "\n  {} = {}  [{}]",
                decisao.chave, decisao.valor, decisao.origem
            ));
        }
        for limite in &self.perfil.limites {
            texto.push_str(&format!("\n  limite declarado: {limite}"));
        }
        texto
    }

    /// Exporta o perfil resolvido no formato `.perfil`, editável e
    /// reimportável sem perda.
    pub fn exportar(&self) -> String {
        let p = &self.perfil;
        let mut texto = String::new();
        texto.push_str("# Perfil de configuracao do nes2gbc (formato em docs/perfis.md)\n");
        texto.push_str(&format!(
            "# Resolvido de: {} | CRC32 PRG+CHR {:08X}\n",
            self.camadas.join(" -> "),
            self.crc
        ));
        texto.push_str(&format!("nome = {}\n", p.nome));
        texto.push_str(&format!("espelhamento = {}\n", p.espelhamento.nome()));
        texto.push_str(&format!("tela.politica = {}\n", p.politica_tela.nome()));
        texto.push_str(&format!("apresentacao.hud = {}\n", p.hud.nome()));
        texto.push_str(&format!("apresentacao.hud_fonte = {}\n", p.hud_fonte.nome()));
        texto.push_str(&format!("apresentacao.hud_linhas_max = {}\n", p.hud_linhas_max));
        texto.push_str(&format!("apresentacao.hud_posicao = {}\n", p.hud_posicao.nome()));
        texto.push_str(&format!("apresentacao.hud_confianca_minima = {}\n", p.hud_confianca_minima.nome()));
        texto.push_str(&format!("apresentacao.logo = {}\n", p.logo.nome()));
        texto.push_str(&format!("apresentacao.texto_tela_cheia = {}\n", p.texto_tela_cheia.nome()));
        texto.push_str(&format!("apresentacao.paleta = {}\n", p.paleta.nome()));
        for campo in &p.hud_campos { texto.push_str(&format!("apresentacao.hud_campo = {}\n", campo.texto())); }
        if let Some(q)=p.quadros_apresentacao { texto.push_str(&format!("descoberta.quadros_apresentacao = {q}\n")); }
        texto.push_str(&format!("som.tick_desacoplado = {}\n", p.tick_audio.nome()));
        texto.push_str(&format!("desempenho.teto_fila_nmi = {}\n", p.teto_fila_nmi));
        texto.push_str(&format!(
            "desempenho.teto_ticks_audio = {}\n",
            p.teto_ticks_audio
        ));
        texto.push_str(&format!(
            "desempenho.rede_neural = {}\n",
            if p.rede_neural { "sim" } else { "nao" }
        ));
        for (nome, ligada) in FRENTES_REDE.iter().zip(p.frentes_rede.iter()) {
            texto.push_str(&format!(
                "rede.{nome} = {}\n",
                if *ligada { "sim" } else { "nao" }
            ));
        }
        texto.push_str(&format!("descoberta.quadros_trace = {}\n", p.quadros_trace));
        for limite in &p.limites {
            texto.push_str(&format!("limite = {limite}\n"));
        }
        texto
    }
}

/// Perfil embutido por mapper. Hoje os mappers geradores (0/2/3) e o
/// MMC1 (1, ainda sem .gbc) herdam o genérico; a camada existe para a
/// decisão de mapper ter onde morar sem virar exceção no código, e o
/// relatório declara a camada aplicada.
pub fn parcial_mapper(mapper: u16) -> Option<PerfilParcial> {
    let nome = match mapper {
        0 => "mapper-0-nrom",
        1 => "mapper-1-mmc1",
        2 => "mapper-2-uxrom",
        3 => "mapper-3-cnrom",
        _ => return None,
    };
    let mut parcial = PerfilParcial {
        nome: Some(nome.to_string()),
        ..Default::default()
    };
    if mapper == 3 {
        parcial.limites.push("CNROM: tabela de apresentacao chaveada por banco CHR; troca de banco muda o glifo sem mudar o indice".to_string());
    }
    if mapper == 2 {
        parcial.limites.push("UxROM/CHR RAM: fonte do HUD amostrada do oraculo e assinatura inclui o bitmap CHR".to_string());
    }
    if mapper == 1 {
        parcial.limites.push(
            "MMC1: oraculo, descoberta e IR provados; ROM .gbc ainda nao gerada"
                .to_string(),
        );
    }
    Some(parcial)
}

/// Perfil embutido por jogo, identificado por CRC32. Devolve também o
/// nome do jogo quando reconhecido.
pub fn parcial_jogo(rom: &Rom) -> Option<PerfilParcial> {
    let antarctic = rom.cabecalho.mapper == 0
        && rom.prg.len() == 16 * 1024
        && rom.chr.len() == 8 * 1024
        && CRC_ANTARCTIC.contains(&crc_rom(rom));
    if antarctic {
        return Some(PerfilParcial {
            nome: Some("antarctic-adventure".to_string()),
            // A placa KONAMI-NROM-128 manda: vertical, mesmo com o
            // cabeçalho da tradução dizendo horizontal.
            espelhamento: Some(EspelhamentoPerfil::Vertical),
            hud: Some(ModoHud::Refluxo),
            logo: Some(ModoLogo::Recompor),
            hud_linhas_max: Some(4),
            limites: vec![
                "etapa 15: HUD/logo por refluxo de tiles integros, paleta viva-lcd refinada e mapa com atributos/corte corrigidos; SOUTHPOLE segue pequeno, laterais do mapa cortadas e a cor exata no CGB-001 ainda precisa confirmar".to_string(),
            ],
            ..Default::default()
        });
    }
    None
}

/// Nomes de perfil embutidos aceitos em `--perfil <nome>`.
pub const NOMES_EMBUTIDOS: [&str; 7] = [
    "automatico",
    "generico",
    "mapper-0",
    "mapper-1",
    "mapper-2",
    "mapper-3",
    "antarctic-adventure",
];

/// Camada embutida por nome. `automatico`/`generico` não forçam nada
/// além do padrão (a detecção por mapper/jogo continua valendo para
/// `automatico`; `generico` pula mapper e jogo — ver `resolver`).
pub fn parcial_embutido(nome: &str) -> Result<Option<PerfilParcial>, String> {
    match nome {
        "automatico" | "generico" => Ok(None),
        "mapper-0" => Ok(parcial_mapper(0)),
        "mapper-1" => Ok(parcial_mapper(1)),
        "mapper-2" => Ok(parcial_mapper(2)),
        "mapper-3" => Ok(parcial_mapper(3)),
        "antarctic-adventure" => Ok(Some(PerfilParcial {
            nome: Some("antarctic-adventure".to_string()),
            espelhamento: Some(EspelhamentoPerfil::Vertical),
            hud: Some(ModoHud::Refluxo),
            logo: Some(ModoLogo::Recompor),
            hud_linhas_max: Some(4),
            ..Default::default()
        })),
        outro => Err(format!(
            "perfil desconhecido: {outro}. Nomes embutidos: {}; ou passe o caminho de um arquivo .perfil",
            NOMES_EMBUTIDOS.join(", ")
        )),
    }
}

fn aplicar(perfil: &mut Perfil, decisoes: &mut Vec<Decisao>, parcial: &PerfilParcial, origem: &str) {
    fn registrar(
        decisoes: &mut Vec<Decisao>,
        chave: &'static str,
        valor: String,
        origem: &str,
    ) {
        decisoes.retain(|d| d.chave != chave);
        decisoes.push(Decisao {
            chave,
            valor,
            origem: origem.to_string(),
        });
    }
    if let Some(nome) = &parcial.nome {
        perfil.nome = nome.clone();
    }
    if let Some(valor) = parcial.espelhamento {
        perfil.espelhamento = valor;
        registrar(decisoes, "espelhamento", valor.nome().to_string(), origem);
    }
    if let Some(valor) = parcial.politica_tela {
        perfil.politica_tela = valor;
        registrar(decisoes, "tela.politica", valor.nome().to_string(), origem);
    }
    if let Some(valor) = parcial.faixa_hud {
        perfil.faixa_hud = valor;
        registrar(
            decisoes,
            "apresentacao.faixa_hud",
            if valor { "sim" } else { "nao" }.to_string(),
            origem,
        );
        if parcial.hud.is_none() {
            perfil.hud = if valor { if perfil.hud==ModoHud::Desligado { ModoHud::Automatico } else { perfil.hud } } else { ModoHud::Desligado };
        }
    }
    if let Some(valor) = parcial.hud {
        perfil.hud = valor;
        perfil.faixa_hud = valor != ModoHud::Desligado;
        registrar(decisoes, "apresentacao.hud", valor.nome().to_string(), origem);
    }
    if let Some(valor) = parcial.hud_fonte { perfil.hud_fonte=valor; registrar(decisoes,"apresentacao.hud_fonte",valor.nome().to_string(),origem); }
    if let Some(valor) = parcial.hud_linhas_max { perfil.hud_linhas_max=valor; registrar(decisoes,"apresentacao.hud_linhas_max",valor.to_string(),origem); }
    if let Some(valor) = parcial.hud_posicao { perfil.hud_posicao=valor; registrar(decisoes,"apresentacao.hud_posicao",valor.nome().to_string(),origem); }
    if let Some(valor) = parcial.hud_confianca_minima { perfil.hud_confianca_minima=valor; registrar(decisoes,"apresentacao.hud_confianca_minima",valor.nome().to_string(),origem); }
    if let Some(valor) = parcial.logo { perfil.logo=valor; registrar(decisoes,"apresentacao.logo",valor.nome().to_string(),origem); }
    if let Some(valor) = parcial.texto_tela_cheia { perfil.texto_tela_cheia=valor; registrar(decisoes,"apresentacao.texto_tela_cheia",valor.nome().to_string(),origem); }
    if let Some(valor) = parcial.paleta { perfil.paleta=valor; registrar(decisoes,"apresentacao.paleta",valor.nome().to_string(),origem); }
    if !parcial.hud_campos.is_empty() {
        perfil.hud_campos = parcial.hud_campos.clone();
        registrar(decisoes,"apresentacao.hud_campo",perfil.hud_campos.iter().map(|c|c.texto()).collect::<Vec<_>>().join("; "),origem);
    }
    if let Some(valor) = parcial.quadros_apresentacao { perfil.quadros_apresentacao=Some(valor); registrar(decisoes,"descoberta.quadros_apresentacao",valor.to_string(),origem); }
    if let Some(valor) = parcial.tick_audio {
        perfil.tick_audio = valor;
        registrar(decisoes, "som.tick_desacoplado", valor.nome().to_string(), origem);
    }
    if let Some(valor) = parcial.teto_fila_nmi {
        perfil.teto_fila_nmi = valor;
        registrar(
            decisoes,
            "desempenho.teto_fila_nmi",
            valor.to_string(),
            origem,
        );
    }
    if let Some(valor) = parcial.teto_ticks_audio {
        perfil.teto_ticks_audio = valor;
        registrar(
            decisoes,
            "desempenho.teto_ticks_audio",
            valor.to_string(),
            origem,
        );
    }
    if let Some(valor) = parcial.rede_neural {
        perfil.rede_neural = valor;
        registrar(
            decisoes,
            "desempenho.rede_neural",
            if valor { "sim" } else { "nao" }.to_string(),
            origem,
        );
    }
    for (indice, valor) in parcial.frentes_rede.iter().enumerate() {
        if let Some(valor) = valor {
            perfil.frentes_rede[indice] = *valor;
            let chave: &'static str = CHAVES_REDE[indice];
            registrar(
                decisoes,
                chave,
                if *valor { "sim" } else { "nao" }.to_string(),
                origem,
            );
        }
    }
    if let Some(valor) = parcial.quadros_trace {
        perfil.quadros_trace = valor;
        registrar(
            decisoes,
            "descoberta.quadros_trace",
            valor.to_string(),
            origem,
        );
    }
    for limite in &parcial.limites {
        if !perfil.limites.contains(limite) {
            perfil.limites.push(limite.clone());
        }
    }
}

/// Resolve o perfil de um ROM.
///
/// - `escolhido`: camada do usuário (nome embutido já traduzido ou
///   arquivo importado), com o rótulo de origem dela.
/// - `somente_generico`: perfil `generico` explícito pula as camadas
///   de mapper e jogo (é como se testa "e se não houvesse exceção?").
/// - `ajustes`: ajustes manuais `--ajuste chave=valor`, maior
///   precedência.
pub fn resolver(
    rom: &Rom,
    escolhido: Option<(&PerfilParcial, &str)>,
    somente_generico: bool,
    ajustes: Option<&PerfilParcial>,
) -> Resolvido {
    let mut perfil = Perfil::default();
    let mut decisoes: Vec<Decisao> = Vec::new();
    let mut camadas = vec!["padrao generico".to_string()];
    // Decisões do padrão, para o relatório nunca ter buraco.
    let padrao = PerfilParcial {
        espelhamento: Some(perfil.espelhamento),
        politica_tela: Some(perfil.politica_tela),
        faixa_hud: Some(perfil.faixa_hud),
        hud: Some(perfil.hud),
        hud_fonte: Some(perfil.hud_fonte),
        hud_linhas_max: Some(perfil.hud_linhas_max),
        hud_posicao: Some(perfil.hud_posicao),
        hud_confianca_minima: Some(perfil.hud_confianca_minima),
        logo: Some(perfil.logo),
        texto_tela_cheia: Some(perfil.texto_tela_cheia),
        paleta: Some(perfil.paleta),
        tick_audio: Some(perfil.tick_audio),
        teto_fila_nmi: Some(perfil.teto_fila_nmi),
        teto_ticks_audio: Some(perfil.teto_ticks_audio),
        rede_neural: Some(perfil.rede_neural),
        frentes_rede: perfil.frentes_rede.map(Some),
        quadros_trace: Some(perfil.quadros_trace),
        ..Default::default()
    };
    aplicar(&mut perfil, &mut decisoes, &padrao, "padrao generico");

    if !somente_generico {
        if let Some(parcial) = parcial_mapper(rom.cabecalho.mapper) {
            let origem = format!(
                "perfil do mapper {} ({})",
                rom.cabecalho.mapper,
                ines::nome_mapper(rom.cabecalho.mapper)
            );
            camadas.push(origem.clone());
            aplicar(&mut perfil, &mut decisoes, &parcial, &origem);
        }
        if let Some(parcial) = parcial_jogo(rom) {
            let origem = format!("perfil do jogo (CRC32 {:08X})", crc_rom(rom));
            camadas.push(origem.clone());
            aplicar(&mut perfil, &mut decisoes, &parcial, &origem);
        }
    }
    if let Some((parcial, origem)) = escolhido {
        camadas.push(origem.to_string());
        aplicar(&mut perfil, &mut decisoes, parcial, origem);
    }
    if let Some(parcial) = ajustes {
        camadas.push("ajustes manuais".to_string());
        aplicar(&mut perfil, &mut decisoes, parcial, "ajuste manual");
    }
    Resolvido {
        perfil,
        crc: crc_rom(rom),
        camadas,
        decisoes,
    }
}

/// Resolução automática pura: padrão → mapper → jogo. É o caminho de
/// quem não informa perfil nenhum, idêntico ao comportamento anterior
/// à etapa 9.
pub fn resolver_automatico(rom: &Rom) -> Resolvido {
    resolver(rom, None, false, None)
}

fn erro_linha(linha: usize, mensagem: String) -> String {
    format!("perfil invalido na linha {}: {}", linha + 1, mensagem)
}

fn analisar_bool(valor: &str) -> Option<bool> {
    match valor {
        "sim" | "true" | "1" | "ligado" => Some(true),
        "nao" | "false" | "0" | "desligado" => Some(false),
        _ => None,
    }
}

/// Aplica uma decisão `chave = valor` a um perfil parcial. Usado pelo
/// arquivo `.perfil` e pelo `--ajuste` da CLI: mesma validação, mesmo
/// erro claro em pt-BR.
pub fn aplicar_decisao(
    parcial: &mut PerfilParcial,
    chave: &str,
    valor: &str,
) -> Result<(), String> {
    let valor = valor.trim();
    match chave.trim() {
        "nome" => {
            if valor.is_empty() {
                return Err("nome do perfil nao pode ser vazio".to_string());
            }
            parcial.nome = Some(valor.to_string());
        }
        "espelhamento" => {
            parcial.espelhamento = Some(match valor {
                "cabecalho" => EspelhamentoPerfil::Cabecalho,
                "horizontal" => EspelhamentoPerfil::Horizontal,
                "vertical" => EspelhamentoPerfil::Vertical,
                "quatro-telas" => EspelhamentoPerfil::QuatroTelas,
                outro => {
                    return Err(format!(
                        "espelhamento invalido: {outro} (use cabecalho, horizontal, vertical ou quatro-telas)"
                    ))
                }
            });
        }
        "tela.politica" => {
            parcial.politica_tela = Some(match valor {
                "faixa-window" => PoliticaTela::FaixaWindow,
                "corte" => PoliticaTela::Corte,
                "camera" => PoliticaTela::Camera,
                outro => {
                    return Err(format!(
                        "tela.politica invalida: {outro} (use faixa-window, corte ou camera)"
                    ))
                }
            });
        }
        "apresentacao.faixa_hud" => {
            if parcial.hud.is_some() { return Err("apresentacao.faixa_hud e apresentacao.hud conflitantes na mesma camada; declare so uma".to_string()); }
            parcial.faixa_hud = Some(analisar_bool(valor).ok_or_else(|| {
                format!("apresentacao.faixa_hud invalido: {valor} (use sim ou nao)")
            })?);
        }
        "apresentacao.hud" => {
            if parcial.faixa_hud.is_some() { return Err("apresentacao.hud e apresentacao.faixa_hud conflitantes na mesma camada; declare so uma".to_string()); }
            parcial.hud = Some(match valor { "automatico"=>ModoHud::Automatico, "refluxo"=>ModoHud::Refluxo, "compacto"=>ModoHud::Compacto, "faixa-comprimida"=>ModoHud::FaixaComprimida, "desligado"=>ModoHud::Desligado, outro=>return Err(format!("apresentacao.hud invalido: {outro} (use automatico, refluxo, compacto, faixa-comprimida ou desligado)")) });
        }
        "apresentacao.hud_fonte" => { parcial.hud_fonte=Some(match valor{"original"=>FonteHud::Original,"propria-se-provada"=>FonteHud::PropriaSeProvada,"propria"=>FonteHud::Propria,outro=>return Err(format!("apresentacao.hud_fonte invalido: {outro}"))}); }
        "apresentacao.hud_linhas_max" => { let n:u8=valor.parse().map_err(|_|format!("apresentacao.hud_linhas_max invalido: {valor} (1 a 6)"))?; if !(1..=6).contains(&n){return Err(format!("apresentacao.hud_linhas_max fora da faixa: {n} (1 a 6)"));} parcial.hud_linhas_max=Some(n); }
        "apresentacao.hud_posicao" => { parcial.hud_posicao=Some(match valor{"original"=>PosicaoHud::Original,"topo"=>PosicaoHud::Topo,"base"=>PosicaoHud::Base,outro=>return Err(format!("apresentacao.hud_posicao invalido: {outro}"))}); }
        "apresentacao.hud_confianca_minima" => { parcial.hud_confianca_minima=Some(match valor{"provado"=>ConfiancaMinima::Provado,"provavel"=>ConfiancaMinima::Provavel,outro=>return Err(format!("apresentacao.hud_confianca_minima invalido: {outro}"))}); }
        "apresentacao.logo" => { parcial.logo=Some(match valor{"automatico"=>ModoLogo::Automatico,"recompor"=>ModoLogo::Recompor,"comprimido"=>ModoLogo::Comprimido,"original"=>ModoLogo::Original,outro=>return Err(format!("apresentacao.logo invalido: {outro}"))}); }
        "apresentacao.texto_tela_cheia" => { parcial.texto_tela_cheia=Some(match valor{"nao"=>TextoTelaCheia::Nao,"refluxo"=>TextoTelaCheia::Refluxo,outro=>return Err(format!("apresentacao.texto_tela_cheia invalido: {outro}"))}); }
        "apresentacao.hud_campo" => { parcial.hud_campos.push(CampoManual::analisar(valor)?); }
        "apresentacao.paleta" => { parcial.paleta=Some(match valor{"viva-lcd"=>PoliticaPaleta::VivaLcd,"fiel"=>PoliticaPaleta::Fiel,"legada"=>PoliticaPaleta::Legada,outro=>return Err(format!("apresentacao.paleta invalido: {outro} (use viva-lcd, fiel ou legada)"))}); }
        "descoberta.quadros_apresentacao" => { let n:u64=valor.parse().map_err(|_|format!("descoberta.quadros_apresentacao invalido: {valor}"))?; if !(60..=360_000).contains(&n){return Err(format!("descoberta.quadros_apresentacao fora da faixa: {n} (60 a 360000)"));} parcial.quadros_apresentacao=Some(n); }
        "som.tick_desacoplado" => {
            parcial.tick_audio = Some(match valor {
                "automatico" => TickAudio::Automatico,
                "ligado" => TickAudio::Ligado,
                "desligado" => TickAudio::Desligado,
                outro => {
                    return Err(format!(
                        "som.tick_desacoplado invalido: {outro} (use automatico, ligado ou desligado)"
                    ))
                }
            });
        }
        "desempenho.teto_fila_nmi" => {
            let numero: u8 = valor.parse().map_err(|_| {
                format!("desempenho.teto_fila_nmi invalido: {valor} (numero de 1 a 63)")
            })?;
            if !(1..=63).contains(&numero) {
                return Err(format!(
                    "desempenho.teto_fila_nmi fora da faixa: {numero} (use de 1 a 63; acima disso os bits do tick de audio colidem)"
                ));
            }
            parcial.teto_fila_nmi = Some(numero);
        }
        "desempenho.teto_ticks_audio" => {
            let numero: u8 = valor.parse().map_err(|_| {
                format!("desempenho.teto_ticks_audio invalido: {valor} (numero de 1 a 16)")
            })?;
            if !(1..=16).contains(&numero) {
                return Err(format!(
                    "desempenho.teto_ticks_audio fora da faixa: {numero} (use de 1 a 16)"
                ));
            }
            parcial.teto_ticks_audio = Some(numero);
        }
        "desempenho.rede_neural" => {
            parcial.rede_neural = Some(analisar_bool(valor).ok_or_else(|| {
                format!("desempenho.rede_neural invalido: {valor} (use sim ou nao)")
            })?);
        }
        chave_rede if chave_rede.starts_with("rede.") => {
            let nome = &chave_rede["rede.".len()..];
            let indice = FRENTES_REDE.iter().position(|n| *n == nome).ok_or_else(|| {
                format!(
                    "frente de rede desconhecida: {nome} (use {})",
                    FRENTES_REDE.join(", ")
                )
            })?;
            parcial.frentes_rede[indice] = Some(analisar_bool(valor).ok_or_else(|| {
                format!("{chave_rede} invalido: {valor} (use sim ou nao)")
            })?);
        }
        "descoberta.quadros_trace" => {
            let numero: u64 = valor.parse().map_err(|_| {
                format!("descoberta.quadros_trace invalido: {valor} (numero de quadros)")
            })?;
            if !(60..=360_000).contains(&numero) {
                return Err(format!(
                    "descoberta.quadros_trace fora da faixa: {numero} (use de 60 a 360000 quadros)"
                ));
            }
            parcial.quadros_trace = Some(numero);
        }
        "limite" => {
            if valor.is_empty() {
                return Err("limite declarado nao pode ser vazio".to_string());
            }
            parcial.limites.push(valor.to_string());
        }
        outra => {
            return Err(format!(
                "chave desconhecida: {outra}. Chaves validas: nome, espelhamento, \
                 tela.politica, apresentacao.faixa_hud, apresentacao.hud, apresentacao.hud_fonte, apresentacao.hud_linhas_max, apresentacao.hud_posicao, apresentacao.hud_confianca_minima, apresentacao.logo, apresentacao.texto_tela_cheia, apresentacao.hud_campo, apresentacao.paleta, descoberta.quadros_apresentacao, som.tick_desacoplado, \
                 desempenho.teto_fila_nmi, desempenho.teto_ticks_audio, desempenho.rede_neural, rede.<frente>, \
                 descoberta.quadros_trace, limite"
            ));
        }
    }
    Ok(())
}

/// Lê um arquivo `.perfil` (texto). Comentários com `#`, linhas em
/// branco ignoradas, uma decisão por linha.
pub fn analisar_texto(texto: &str) -> Result<PerfilParcial, String> {
    let mut parcial = PerfilParcial::default();
    for (indice, linha_bruta) in texto.lines().enumerate() {
        let linha = linha_bruta.split('#').next().unwrap_or("").trim();
        if linha.is_empty() {
            continue;
        }
        let Some((chave, valor)) = linha.split_once('=') else {
            return Err(erro_linha(
                indice,
                format!("esperado 'chave = valor', veio: {linha_bruta:?}"),
            ));
        };
        aplicar_decisao(&mut parcial, chave.trim(), valor.trim())
            .map_err(|mensagem| erro_linha(indice, mensagem))?;
    }
    Ok(parcial)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rom(mapper: u16, prg: Vec<u8>, chr: Vec<u8>, espelhamento: Espelhamento) -> Rom {
        Rom {
            cabecalho: ines::Cabecalho {
                tamanho_prg: prg.len(),
                tamanho_chr: chr.len(),
                mapper,
                submapper: 0,
                espelhamento,
                bateria: false,
                treinador: false,
                nes2: false,
                bytes_extras: 0,
            },
            prg,
            chr,
            treinador: Vec::new(),
        }
    }

    #[test]
    fn padrao_e_o_comportamento_de_hoje() {
        let rom = rom(0, vec![0; 32 * 1024], vec![0; 8 * 1024], Espelhamento::Horizontal);
        let resolvido = resolver_automatico(&rom);
        assert_eq!(resolvido.perfil.teto_fila_nmi, 32);
        assert_eq!(resolvido.perfil.teto_ticks_audio, 3);
        assert_eq!(resolvido.perfil.quadros_trace, 1800);
        assert_eq!(resolvido.perfil.tick_audio, TickAudio::Automatico);
        assert_eq!(
            resolvido.perfil.espelhamento.resolver(&rom),
            Espelhamento::Horizontal
        );
    }

    #[test]
    fn precedencia_jogo_vence_mapper_e_ajuste_vence_jogo() {
        // ROM com o CRC do Antarctic nao da para forjar barato; usa a
        // camada escolhida como se fosse a do jogo e o ajuste manual
        // por cima, que e a ordem que importa provar.
        let rom = rom(2, vec![0; 64 * 1024], Vec::new(), Espelhamento::Horizontal);
        let escolhido = PerfilParcial {
            espelhamento: Some(EspelhamentoPerfil::Vertical),
            teto_fila_nmi: Some(8),
            ..Default::default()
        };
        let ajustes = PerfilParcial {
            teto_fila_nmi: Some(16),
            ..Default::default()
        };
        let resolvido = resolver(
            &rom,
            Some((&escolhido, "perfil escolhido")),
            false,
            Some(&ajustes),
        );
        assert_eq!(resolvido.perfil.espelhamento, EspelhamentoPerfil::Vertical);
        assert_eq!(resolvido.perfil.teto_fila_nmi, 16);
        let origem_fila = resolvido
            .decisoes
            .iter()
            .find(|d| d.chave == "desempenho.teto_fila_nmi")
            .unwrap();
        assert_eq!(origem_fila.origem, "ajuste manual");
        assert!(resolvido.camadas.iter().any(|c| c.contains("mapper 2")));
    }

    #[test]
    fn generico_explicito_pula_mapper_e_jogo() {
        let rom = rom(1, vec![0; 64 * 1024], vec![0; 16 * 1024], Espelhamento::Horizontal);
        let resolvido = resolver(&rom, None, true, None);
        assert_eq!(resolvido.camadas, vec!["padrao generico".to_string()]);
        assert!(resolvido.perfil.limites.is_empty());
    }

    #[test]
    fn arquivo_valido_e_exportacao_reimportavel() {
        let texto = "\
# meu perfil
nome = teste
espelhamento = vertical
tela.politica = faixa-window
apresentacao.faixa_hud = sim
som.tick_desacoplado = desligado
desempenho.teto_fila_nmi = 8
desempenho.teto_ticks_audio = 2
descoberta.quadros_trace = 3600
limite = so para teste
";
        let parcial = analisar_texto(texto).unwrap();
        assert_eq!(parcial.nome.as_deref(), Some("teste"));
        assert_eq!(parcial.teto_fila_nmi, Some(8));
        let rom = rom(0, vec![0; 32 * 1024], vec![0; 8 * 1024], Espelhamento::Horizontal);
        let resolvido = resolver(&rom, Some((&parcial, "arquivo teste.perfil")), false, None);
        let exportado = resolvido.exportar();
        let reimportado = analisar_texto(&exportado).unwrap();
        assert_eq!(reimportado.espelhamento, Some(EspelhamentoPerfil::Vertical));
        assert_eq!(reimportado.tick_audio, Some(TickAudio::Desligado));
        assert_eq!(reimportado.quadros_trace, Some(3600));
        assert_eq!(reimportado.limites.len(), 1);
    }

    #[test]
    fn arquivo_invalido_erro_claro_com_linha() {
        let erro = analisar_texto("nome = x\nchave.errada = 1\n").unwrap_err();
        assert!(erro.contains("linha 2"), "{erro}");
        assert!(erro.contains("chave desconhecida"), "{erro}");
        let erro = analisar_texto("desempenho.teto_fila_nmi = 99\n").unwrap_err();
        assert!(erro.contains("fora da faixa"), "{erro}");
        let erro = analisar_texto("espelhamento = diagonal\n").unwrap_err();
        assert!(erro.contains("espelhamento invalido"), "{erro}");
        let erro = analisar_texto("sem igual\n").unwrap_err();
        assert!(erro.contains("chave = valor"), "{erro}");
    }

    #[test]
    fn apresentacao_etapa12_precedencia_exportacao_e_conflito() {
        let texto="apresentacao.hud = refluxo\napresentacao.hud_linhas_max = 4\napresentacao.hud_campo = linha=3 colunas=2-10 destino=0,0\ndescoberta.quadros_apresentacao = 2400\n";
        let parcial=analisar_texto(texto).unwrap();
        assert_eq!(parcial.hud,Some(ModoHud::Refluxo));
        assert_eq!(parcial.hud_campos.len(),1);
        let rom=rom(0,vec![0;32*1024],vec![0;8*1024],Espelhamento::Horizontal);
        let ajustes=PerfilParcial{hud:Some(ModoHud::FaixaComprimida),..Default::default()};
        let resolvido=resolver(&rom,Some((&parcial,"arquivo")),false,Some(&ajustes));
        assert_eq!(resolvido.perfil.hud,ModoHud::FaixaComprimida);
        assert_eq!(resolvido.perfil.hud_linhas_max,4);
        let reimportado=analisar_texto(&resolvido.exportar()).unwrap();
        assert_eq!(reimportado.hud,Some(ModoHud::FaixaComprimida));
        assert_eq!(reimportado.hud_campos.len(),1);
        assert!(analisar_texto("apresentacao.faixa_hud = nao\napresentacao.hud = refluxo\n").unwrap_err().contains("conflitantes"));
        let desligado=resolver(&rom,Some((&analisar_texto("apresentacao.faixa_hud = nao\n").unwrap(),"arquivo")),false,None);
        assert_eq!(desligado.perfil.hud,ModoHud::Desligado);
    }

    #[test]
    fn paleta_etapa13_padrao_precedencia_e_exportacao() {
        let rom = rom(0, vec![0; 32 * 1024], vec![0; 8 * 1024], Espelhamento::Horizontal);
        // Padrao generico: viva-lcd (correcao do relato de hardware).
        assert_eq!(resolver_automatico(&rom).perfil.paleta, PoliticaPaleta::VivaLcd);
        let parcial = analisar_texto("apresentacao.paleta = fiel\n").unwrap();
        assert_eq!(parcial.paleta, Some(PoliticaPaleta::Fiel));
        let ajustes = PerfilParcial { paleta: Some(PoliticaPaleta::Legada), ..Default::default() };
        let resolvido = resolver(&rom, Some((&parcial, "arquivo")), false, Some(&ajustes));
        assert_eq!(resolvido.perfil.paleta, PoliticaPaleta::Legada);
        let origem = resolvido.decisoes.iter().find(|d| d.chave == "apresentacao.paleta").unwrap();
        assert_eq!(origem.origem, "ajuste manual");
        let reimportado = analisar_texto(&resolvido.exportar()).unwrap();
        assert_eq!(reimportado.paleta, Some(PoliticaPaleta::Legada));
        assert!(analisar_texto("apresentacao.paleta = neon\n").unwrap_err().contains("viva-lcd, fiel ou legada"));
    }

    #[test]
    fn embutidos_e_desconhecido() {
        assert!(parcial_embutido("automatico").unwrap().is_none());
        assert!(parcial_embutido("mapper-2").unwrap().is_some());
        assert_eq!(
            parcial_embutido("antarctic-adventure")
                .unwrap()
                .unwrap()
                .espelhamento,
            Some(EspelhamentoPerfil::Vertical)
        );
        assert!(parcial_embutido("zelda").unwrap_err().contains("desconhecido"));
    }
}

// ---------------------------------------------------------------------------
// Etapa 15: estado de treino da rede por ROM (autotreino pelo perfil)
//
// Formato declarado: arquivo companheiro do .perfil, texto
// `chave = valor` versionado (`<perfil>.rede`, ou `<rom>.perfil.rede`
// sem perfil informado), 100% local no PC. Guarda, por frente:
// precisão medida, precisão da regra determinística (linha de base),
// confiança média, exemplos/contraexemplos acumulados, rodadas de
// treino e os pesos do classificador como texto opaco (quem entende
// é crates/rede_neural). Exportar/importar junto do .perfil é copiar
// esse companheiro validando CRC e versão. Nada sai da máquina.
// ---------------------------------------------------------------------------

pub const VERSAO_ESTADO_REDE: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EstadoFrenteRede {
    pub nome: String,
    pub ligada: bool,
    /// Precisão held-out medida da rede (0..1).
    pub precisao: f64,
    /// Precisão da regra determinística no mesmo held-out (base).
    pub precisao_regra: f64,
    pub confianca_media: f64,
    pub exemplos: usize,
    pub contraexemplos: usize,
    /// Pesos serializados (opaco para o perfil).
    pub pesos: String,
    /// Verdadeiro quando a precisão caiu abaixo da base e a frente
    /// voltou ao determinístico (declarado no relatório).
    pub voltou_ao_deterministico: bool,
}

/// Categorias do canal "Relatar problema nesta ROM" (etapa 15).
pub const CATEGORIAS_RELATO: [&str; 9] = [
    "cor", "mapa", "hud_contador", "grafico_buracos", "som", "lentidao",
    "controle", "progressao", "travou",
];

/// Estados de um relato, do registro à confirmação em hardware.
pub const ESTADOS_RELATO: [&str; 5] = [
    "relatado", "corrigido_na_conversao", "aguardando_reteste",
    "confirmado", "persiste",
];

/// Frente da rede que recebe prioridade de treino/correção por
/// categoria de relato (cor é da apresentação/paleta, fora das 13
/// frentes: prioridade declarada, sem frente).
pub fn frente_do_relato(categoria: &str) -> Option<&'static str> {
    match categoria {
        "mapa" => Some("camera_jogador"),
        "hud_contador" => Some("camera_hud"),
        "grafico_buracos" => Some("codigo_dado"),
        "som" => Some("audio"),
        "lentidao" => Some("hram"),
        "controle" => Some("rotinas"),
        "progressao" | "travou" => Some("saltos"),
        _ => None,
    }
}

/// Um problema relatado pelo usuário nesta ROM: dado rotulado local,
/// exportável com o perfil treinado, prioridade de treino/correção.
#[derive(Clone, Debug, PartialEq)]
pub struct RelatoProblema {
    pub id: u64,
    pub categoria: String,
    pub descricao: String,
    pub cena: String,
    /// Referência ao anexo (nome do arquivo; a cópia local, quando
    /// feita, mora em `<estado>.anexos/` ao lado do companheiro).
    pub anexo: String,
    pub estado: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EstadoTreinoRede {
    pub versao: u32,
    /// CRC32 PRG+CHR da ROM dona do estado.
    pub crc: u32,
    pub rodadas: u64,
    pub frentes: Vec<EstadoFrenteRede>,
    pub relatos: Vec<RelatoProblema>,
}

impl EstadoTreinoRede {
    pub fn novo(crc: u32) -> Self {
        Self { versao: VERSAO_ESTADO_REDE, crc, rodadas: 0, frentes: Vec::new(), relatos: Vec::new() }
    }

    pub fn frente(&self, nome: &str) -> Option<&EstadoFrenteRede> {
        self.frentes.iter().find(|f| f.nome == nome)
    }

    pub fn frente_mut(&mut self, nome: &str) -> &mut EstadoFrenteRede {
        if let Some(i) = self.frentes.iter().position(|f| f.nome == nome) {
            &mut self.frentes[i]
        } else {
            self.frentes.push(EstadoFrenteRede {
                nome: nome.to_string(),
                ..Default::default()
            });
            self.frentes.last_mut().unwrap()
        }
    }

    /// Regra dura: se a precisão medida cair abaixo da linha de base
    /// determinística, a frente desliga e volta ao determinístico.
    /// Devolve as frentes revertidas nesta chamada.
    pub fn aplicar_reversao(&mut self) -> Vec<String> {
        let mut revertidas = Vec::new();
        for frente in &mut self.frentes {
            if frente.exemplos > 0 && frente.precisao < frente.precisao_regra {
                if frente.ligada || !frente.voltou_ao_deterministico {
                    revertidas.push(frente.nome.clone());
                }
                frente.ligada = false;
                frente.voltou_ao_deterministico = true;
            }
        }
        revertidas
    }

    pub fn exportar_texto(&self) -> String {
        let mut texto = String::new();
        texto.push_str("# Estado de treino da rede neural do nes2gbc (etapa 15)\n");
        texto.push_str("# Local no PC; acompanha o .perfil. A rede propoe, a prova dispoe.\n");
        texto.push_str(&format!("versao = {}\n", self.versao));
        texto.push_str(&format!("crc = {:08X}\n", self.crc));
        texto.push_str(&format!("rodadas = {}\n", self.rodadas));
        for frente in &self.frentes {
            texto.push_str(&format!(
                "frente.{} = ligada:{} precisao:{:.6} regra:{:.6} confianca:{:.6} exemplos:{} contraexemplos:{} deterministico:{}\n",
                frente.nome,
                if frente.ligada { "sim" } else { "nao" },
                frente.precisao,
                frente.precisao_regra,
                frente.confianca_media,
                frente.exemplos,
                frente.contraexemplos,
                if frente.voltou_ao_deterministico { "sim" } else { "nao" },
            ));
            if !frente.pesos.is_empty() {
                texto.push_str(&format!("pesos.{} = {}\n", frente.nome, frente.pesos));
            }
        }
        for relato in &self.relatos {
            texto.push_str(&format!(
                "relato.{} = categoria:{} estado:{} cena:{} anexo:{} descricao:{}\n",
                relato.id,
                relato.categoria,
                relato.estado,
                codificar_texto_livre(&relato.cena),
                codificar_texto_livre(&relato.anexo),
                codificar_texto_livre(&relato.descricao),
            ));
        }
        texto
    }

    /// Adiciona relato validando categoria; devolve o id atribuído.
    pub fn adicionar_relato(
        &mut self,
        categoria: &str,
        descricao: &str,
        cena: &str,
        anexo: &str,
    ) -> Result<u64, String> {
        if !CATEGORIAS_RELATO.contains(&categoria) {
            return Err(format!(
                "categoria de relato desconhecida: {categoria} (use {})",
                CATEGORIAS_RELATO.join(", ")
            ));
        }
        let id = self.relatos.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.relatos.push(RelatoProblema {
            id,
            categoria: categoria.to_string(),
            descricao: descricao.to_string(),
            cena: cena.to_string(),
            anexo: anexo.to_string(),
            estado: "relatado".to_string(),
        });
        Ok(id)
    }

    pub fn definir_estado_relato(&mut self, id: u64, estado: &str) -> Result<(), String> {
        if !ESTADOS_RELATO.contains(&estado) {
            return Err(format!(
                "estado de relato desconhecido: {estado} (use {})",
                ESTADOS_RELATO.join(", ")
            ));
        }
        let relato = self
            .relatos
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| format!("relato {id} nao existe nesta ROM"))?;
        relato.estado = estado.to_string();
        Ok(())
    }

    /// Problemas conhecidos ainda não confirmados, para o relatório
    /// da conversão seguinte listar.
    pub fn problemas_conhecidos(&self) -> Vec<&RelatoProblema> {
        self.relatos.iter().filter(|r| r.estado != "confirmado").collect()
    }

    pub fn analisar_texto(texto: &str) -> Result<Self, String> {
        let mut estado = EstadoTreinoRede { versao: 0, crc: 0, rodadas: 0, frentes: Vec::new(), relatos: Vec::new() };
        for (indice, linha_bruta) in texto.lines().enumerate() {
            let linha = linha_bruta.split('#').next().unwrap_or("").trim();
            if linha.is_empty() {
                continue;
            }
            let (chave, valor) = linha
                .split_once('=')
                .ok_or_else(|| erro_linha(indice, format!("esperado 'chave = valor', veio: {linha_bruta:?}")))?;
            let (chave, valor) = (chave.trim(), valor.trim());
            match chave {
                "versao" => {
                    estado.versao = valor.parse().map_err(|_| erro_linha(indice, "versao invalida".into()))?;
                    if estado.versao != VERSAO_ESTADO_REDE {
                        return Err(erro_linha(indice, format!(
                            "versao de estado de rede nao suportada: {} (suportada: {})",
                            estado.versao, VERSAO_ESTADO_REDE
                        )));
                    }
                }
                "crc" => {
                    estado.crc = u32::from_str_radix(valor, 16)
                        .map_err(|_| erro_linha(indice, "crc invalido (hexadecimal)".into()))?;
                }
                "rodadas" => {
                    estado.rodadas = valor.parse().map_err(|_| erro_linha(indice, "rodadas invalido".into()))?;
                }
                chave_frente if chave_frente.starts_with("frente.") => {
                    let nome = &chave_frente["frente.".len()..];
                    if !FRENTES_REDE.contains(&nome) {
                        return Err(erro_linha(indice, format!("frente de rede desconhecida: {nome}")));
                    }
                    let frente = estado.frente_mut(nome);
                    for parte in valor.split_whitespace() {
                        let (campo, v) = parte.split_once(':')
                            .ok_or_else(|| erro_linha(indice, format!("campo invalido: {parte}")))?;
                        match campo {
                            "ligada" => frente.ligada = v == "sim",
                            "precisao" => frente.precisao = v.parse().map_err(|_| erro_linha(indice, "precisao invalida".into()))?,
                            "regra" => frente.precisao_regra = v.parse().map_err(|_| erro_linha(indice, "regra invalida".into()))?,
                            "confianca" => frente.confianca_media = v.parse().map_err(|_| erro_linha(indice, "confianca invalida".into()))?,
                            "exemplos" => frente.exemplos = v.parse().map_err(|_| erro_linha(indice, "exemplos invalido".into()))?,
                            "contraexemplos" => frente.contraexemplos = v.parse().map_err(|_| erro_linha(indice, "contraexemplos invalido".into()))?,
                            "deterministico" => frente.voltou_ao_deterministico = v == "sim",
                            outro => return Err(erro_linha(indice, format!("campo desconhecido: {outro}"))),
                        }
                    }
                }
                chave_relato if chave_relato.starts_with("relato.") => {
                    let id: u64 = chave_relato["relato.".len()..]
                        .parse()
                        .map_err(|_| erro_linha(indice, "id de relato invalido".into()))?;
                    let mut relato = RelatoProblema {
                        id,
                        categoria: String::new(),
                        descricao: String::new(),
                        cena: String::new(),
                        anexo: String::new(),
                        estado: "relatado".to_string(),
                    };
                    for parte in valor.split_whitespace() {
                        let (campo, v) = parte.split_once(':')
                            .ok_or_else(|| erro_linha(indice, format!("campo de relato invalido: {parte}")))?;
                        match campo {
                            "categoria" => relato.categoria = v.to_string(),
                            "estado" => relato.estado = v.to_string(),
                            "cena" => relato.cena = decodificar_texto_livre(v),
                            "anexo" => relato.anexo = decodificar_texto_livre(v),
                            "descricao" => relato.descricao = decodificar_texto_livre(v),
                            outro => return Err(erro_linha(indice, format!("campo de relato desconhecido: {outro}"))),
                        }
                    }
                    if !CATEGORIAS_RELATO.contains(&relato.categoria.as_str()) {
                        return Err(erro_linha(indice, format!("categoria de relato desconhecida: {}", relato.categoria)));
                    }
                    if !ESTADOS_RELATO.contains(&relato.estado.as_str()) {
                        return Err(erro_linha(indice, format!("estado de relato desconhecido: {}", relato.estado)));
                    }
                    estado.relatos.push(relato);
                }
                chave_pesos if chave_pesos.starts_with("pesos.") => {
                    let nome = &chave_pesos["pesos.".len()..];
                    if !FRENTES_REDE.contains(&nome) {
                        return Err(erro_linha(indice, format!("frente de rede desconhecida: {nome}")));
                    }
                    estado.frente_mut(nome).pesos = valor.to_string();
                }
                outra => {
                    return Err(erro_linha(indice, format!("chave desconhecida no estado de rede: {outra}")));
                }
            }
        }
        if estado.versao == 0 {
            return Err("estado de rede sem versao".to_string());
        }
        Ok(estado)
    }
}

/// Texto livre (descrição/cena/anexo) numa linha só: espaços e
/// separadores viram %XX, reversível.
fn codificar_texto_livre(texto: &str) -> String {
    let mut saida = String::new();
    for byte in texto.bytes() {
        if byte.is_ascii_graphic() && !matches!(byte, b'%' | b':' | b'=' | b'#') {
            saida.push(byte as char);
        } else {
            saida.push_str(&format!("%{byte:02X}"));
        }
    }
    saida
}

fn decodificar_texto_livre(texto: &str) -> String {
    let bytes = texto.as_bytes();
    let mut saida: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(valor) = u8::from_str_radix(&texto[i + 1..i + 3], 16) {
                saida.push(valor);
                i += 3;
                continue;
            }
        }
        saida.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&saida).into_owned()
}

#[cfg(test)]
mod testes_estado_rede {
    use super::*;

    #[test]
    fn estado_treino_roundtrip_e_reversao() {
        let mut estado = EstadoTreinoRede::novo(0x3602_4195);
        estado.rodadas = 3;
        let frente = estado.frente_mut("codigo_dado");
        frente.ligada = true;
        frente.precisao = 0.91;
        frente.precisao_regra = 0.68;
        frente.confianca_media = 0.87;
        frente.exemplos = 1200;
        frente.contraexemplos = 17;
        frente.pesos = "14,32,16,7;0.1,-0.2".to_string();
        let texto = estado.exportar_texto();
        let lido = EstadoTreinoRede::analisar_texto(&texto).unwrap();
        assert_eq!(lido, estado);
        // Queda de precisao abaixo da base: volta ao deterministico.
        let mut caido = lido.clone();
        caido.frente_mut("codigo_dado").precisao = 0.50;
        let revertidas = caido.aplicar_reversao();
        assert_eq!(revertidas, vec!["codigo_dado".to_string()]);
        let frente = caido.frente("codigo_dado").unwrap();
        assert!(!frente.ligada && frente.voltou_ao_deterministico);
        // Versao desconhecida e recusada com motivo.
        assert!(EstadoTreinoRede::analisar_texto("versao = 99\ncrc = 00000000\n").is_err());
    }

    #[test]
    fn relato_roundtrip_estado_e_prioridade() {
        let mut estado = EstadoTreinoRede::novo(0x3602_4195);
        let id = estado
            .adicionar_relato("cor", "cores incorretas na pista: azul virou verde (ção)", "fase 1", "foto pista.jpg")
            .unwrap();
        assert_eq!(id, 1);
        assert!(estado.adicionar_relato("inventada", "x", "", "").is_err());
        estado.definir_estado_relato(id, "aguardando_reteste").unwrap();
        assert!(estado.definir_estado_relato(id, "sumiu").is_err());
        let lido = EstadoTreinoRede::analisar_texto(&estado.exportar_texto()).unwrap();
        assert_eq!(lido, estado);
        assert_eq!(lido.problemas_conhecidos().len(), 1);
        assert_eq!(frente_do_relato("som"), Some("audio"));
        assert_eq!(frente_do_relato("cor"), None);
    }

    #[test]
    fn treze_frentes_no_perfil_sem_recusa() {
        assert_eq!(FRENTES_REDE.len(), 13);
        let parcial = analisar_texto(
            "rede.ilegais = sim\nrede.mapper_irq = sim\nrede.camera_jogador = sim\nrede.audio_detalhe = sim\nrede.sram_bateria = sim\nrede.especiais = sim\n",
        )
        .unwrap();
        assert!(parcial.frentes_rede[7..].iter().all(|v| *v == Some(true)));
        let rom = Rom {
            cabecalho: ines::Cabecalho {
                tamanho_prg: 32 * 1024, tamanho_chr: 8 * 1024, mapper: 0,
                submapper: 0, espelhamento: Espelhamento::Horizontal,
                bateria: false, treinador: false, nes2: false, bytes_extras: 0,
            },
            prg: vec![0; 32 * 1024], chr: vec![0; 8 * 1024], treinador: Vec::new(),
        };
        let resolvido = resolver(&rom, Some((&parcial, "teste")), false, None);
        assert!(resolvido.perfil.frentes_rede[7..].iter().all(|v| *v));
        let exportado = resolvido.exportar();
        assert!(exportado.contains("rede.especiais = sim"));
        assert!(analisar_texto(&exportado).is_ok());
    }
}
