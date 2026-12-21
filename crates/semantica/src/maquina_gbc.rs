// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Máquina semântica do GBC (etapa 3 do plano em
//! `workspace/proactivity/nes2gbc-maquina-semantica/`): o hardware alvo
//! como **catálogo de capacidades com custo em ciclos T**, e a conversa
//! com a IR — dado um efeito/bloco, responder se cabe, quanto custa e,
//! onde não couber ou custar caro, qual reescrita se propõe/aplica.
//!
//! Convenções de custo (declaradas, não escondidas):
//! - Ciclo T = ciclo de relógio do GBC. Em velocidade dupla são
//!   8.388.608 T/s; um quadro do NES (60,0988/s) tem ~139.600 T de
//!   orçamento ([`ORCAMENTO_T_POR_QUADRO`]).
//! - Custos de hardware (HDMA, DMA de OAM, escrita de paleta) são os do
//!   hardware real. Custos de código gerado ([`custo_no`]) são estimativa
//!   do caminho típico do rebaixador (registradores residentes B/C/D/E,
//!   flags N/Z preguiçosas dentro do bloco, shim específico por efeito),
//!   não medição: a comparação estimado × medido vai no relatório da
//!   etapa, com o erro declarado.
//! - A apresentação por quadro ([`custo_apresentacao`]) estima a
//!   materialização provada da 0.5.5 (janela BG copiada + GDMA, faixa
//!   Window do HUD/logo, paletas RGB555, OAM convertida + DMA FF46).

use std::collections::BTreeMap;

use crate::ir_semantica::{
    AlvoDeslocamento, BlocoSemantico, Condicao, Destino, EfeitoClassificado, Fonte, NoSemantico,
    Operacao, ProgramaElevado,
};
use crate::Trace;

/// Orçamento de ciclos T por quadro do NES em velocidade dupla:
/// 8.388.608 / 60,0988 ≈ 139.581, arredondado como no plano (~139,6 mil).
pub const ORCAMENTO_T_POR_QUADRO: u32 = 139_600;

/// Prazo do VBlank em dots (etapa 5): 10 linhas × 456 dots. É o
/// orçamento duro da apresentação na ISR: GDMA custa 32 dots por
/// bloco de 16 bytes em qualquer velocidade (a CPU dobra, o DMA
/// não), o DMA de OAM 640 dots e escrita de paleta em modo 3 é
/// ignorada pelo hardware. Estourar o prazo rasga sprite e perde
/// paleta sem retry — por isso a ISR ordena OAM/paletas primeiro
/// e adia atributos da janela quando a soma não cabe
/// ([`custo_vblank_dots`]).
pub const VBLANK_DOTS: u32 = 4560;
/// Dots por bloco de GDMA/HDMA (16 bytes), qualquer velocidade.
pub const GDMA_DOTS_POR_BLOCO: u32 = 32;
/// Dots do DMA de OAM (160 bytes), qualquer velocidade.
pub const DMA_OAM_DOTS: u32 = 640;

/// Uma capacidade do hardware alvo, com limite e custo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capacidade {
    pub nome: &'static str,
    pub descricao: &'static str,
    /// Custo em ciclos T da operação elementar descrita.
    pub custo_t: u32,
    /// Limite físico relevante (0 = sem limite numérico simples).
    pub limite: u32,
}

/// Catálogo de capacidades do GBC com custo (desenho 3.2 do plano).
pub fn catalogo() -> Vec<Capacidade> {
    vec![
        Capacidade {
            nome: "bg_mapa",
            descricao: "BG 32x32 tiles com atributos por tile (VRAM banco 1), mapa $9800/$9C00",
            custo_t: 0,
            limite: 32 * 32,
        },
        Capacidade {
            nome: "window_faixa",
            descricao: "Window (WX/WY) sobreposta; faixa de HUD/logo com corte por STAT/LYC",
            custo_t: 0,
            limite: 144,
        },
        Capacidade {
            nome: "sprites",
            descricao: "Sprites OAM 8x8/8x16, 40 no total (NES tem 64: exige política de corte)",
            custo_t: 0,
            limite: 40,
        },
        Capacidade {
            nome: "sprites_por_linha",
            descricao: "Máximo de sprites desenhados por scanline (NES: 8)",
            custo_t: 0,
            limite: 10,
        },
        Capacidade {
            nome: "gdma",
            descricao: "GDMA (FF51-FF55): 16 bytes por bloco, CPU parada, 32 dots/bloco em qualquer velocidade (=64 T em dupla)",
            custo_t: 64,
            limite: 0x7ff0,
        },
        Capacidade {
            nome: "hdma",
            descricao: "HDMA por HBlank: 16 bytes por linha, 32 dots/bloco em qualquer velocidade (=64 T em dupla)",
            custo_t: 64,
            limite: 144 * 16,
        },
        Capacidade {
            nome: "paletas_rgb555",
            descricao: "8 paletas BG + 8 OBJ, 4 cores RGB555 cada (BCPS/BCPD, OCPS/OCPD); escrita em modo 3 ignorada: só no VBlank/HBlank, ~80 T por cor alterada no laço da ISR",
            custo_t: 80,
            limite: 64,
        },
        Capacidade {
            nome: "vram_bancos",
            descricao: "VRAM 16 KiB em 2 bancos (VBK): tiles no banco 0, atributos/tiles no banco 1",
            custo_t: 12,
            limite: 16 * 1024,
        },
        Capacidade {
            nome: "mbc5_bancos",
            descricao: "MBC5: bancos de 16 KiB em $4000-$7FFF (codigo, PRG por banco, CHR, tabela do despachante por banco PRG)",
            custo_t: 20,
            limite: 512,
        },
        Capacidade {
            nome: "wram_bancos",
            descricao: "WRAM 32 KiB: $C000 fixo + $D000 em 7 bancos (SVBK); troca custa ldh",
            custo_t: 12,
            limite: 32 * 1024,
        },
        Capacidade {
            nome: "mbc5",
            descricao: "MBC5: bancos ROM de 16 KiB em $4000-$7FFF; troca de banco de código exige trampolim no banco 0",
            custo_t: 36,
            limite: 512,
        },
        Capacidade {
            nome: "dma_oam",
            descricao: "DMA FF46: 160 bytes para a OAM em 640 dots em qualquer velocidade (=1280 T em dupla), rotina em HRAM",
            custo_t: 1280,
            limite: 160,
        },
        Capacidade {
            nome: "som_ch1",
            descricao: "CH1 pulso com sweep (NR10-NR14); recebe o pulso 1 do NES",
            custo_t: 16,
            limite: 0,
        },
        Capacidade {
            nome: "som_ch2",
            descricao: "CH2 pulso (NR21-NR24); recebe o pulso 2 do NES",
            custo_t: 16,
            limite: 0,
        },
        Capacidade {
            nome: "som_ch3",
            descricao: "CH3 wave RAM 32 amostras de 4 bits (NR30-NR34); recebe o triângulo do NES",
            custo_t: 16,
            limite: 32,
        },
        Capacidade {
            nome: "som_ch4",
            descricao: "CH4 ruído LFSR (NR41-NR44); recebe o ruído do NES",
            custo_t: 16,
            limite: 0,
        },
        Capacidade {
            nome: "velocidade_dupla",
            descricao: "KEY1: CPU a 8.388.608 T/s; VRAM/OAM e HDMA não dobram junto",
            custo_t: 0,
            limite: 8_388_608,
        },
        Capacidade {
            nome: "interrupcoes",
            descricao: "VBlank (LY=144), STAT/LYC, timer, serial, joypad; entrega ~20 T",
            custo_t: 20,
            limite: 0,
        },
    ]
}

/// Reescrita que a conversa propõe (e o rebaixador aplica onde a prova
/// fecha; onde não fecha, fica proposta declarada, nunca chute).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reescrita {
    /// Shim gerado específico para este efeito daquele jogo, chamando
    /// direto o corpo de materialização — sem interpretar registrador
    /// da PPU/APU em tempo de execução no caminho principal.
    ShimEspecifico(String),
    /// Fundir escritas vizinhas (par de latch $2005/$2006, par de
    /// registradores APU) numa chamada só com valor de 16 bits.
    FundirEscritas(String),
    /// Laço de cópia para a VRAM virando GDMA/HDMA ou bloco desenrolado.
    LacoCopiaParaBloco { bytes: usize },
    /// 64 sprites do NES em 40 do GBC: manter os visíveis por
    /// prioridade, esconder o resto (política da materialização).
    CorteSprites { de: usize, para: usize },
    /// HUD/logo do NES (256 px) na faixa Window comprimida 256→160.
    HudParaWindow,
    /// Flags N/Z preguiçosas dentro do bloco: materializar em E uma
    /// vez na saída, ou nunca se mortas com prova.
    FlagsPreguicosas,
}

impl Reescrita {
    pub fn descrever(&self) -> String {
        match self {
            Self::ShimEspecifico(nome) => format!("shim específico gerado: {nome}"),
            Self::FundirEscritas(o_que) => format!("fundir escritas: {o_que}"),
            Self::LacoCopiaParaBloco { bytes } => {
                format!("laço de cópia de {bytes} bytes -> GDMA/bloco desenrolado")
            }
            Self::CorteSprites { de, para } => {
                format!("corte de sprites {de} -> {para} por prioridade/visibilidade")
            }
            Self::HudParaWindow => "HUD/logo -> faixa Window comprimida 256->160".to_string(),
            Self::FlagsPreguicosas => {
                "flags N/Z preguiçosas no bloco (materializar uma vez na saída)".to_string()
            }
        }
    }
}

/// Resposta da máquina do GBC a um efeito da IR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Avaliacao {
    pub cabe: bool,
    /// Custo estimado em T de materializar o efeito uma vez.
    pub custo_t: u32,
    pub capacidade: &'static str,
    pub reescrita: Option<Reescrita>,
    pub observacao: String,
}

fn shim(nome: &str) -> Option<Reescrita> {
    Some(Reescrita::ShimEspecifico(nome.to_string()))
}

/// A conversa efeito → capacidade/custo/reescrita.
pub fn avaliar_efeito(efeito: EfeitoClassificado) -> Avaliacao {
    use EfeitoClassificado::*;
    match efeito {
        DefinirControlePpu => Avaliacao {
            cabe: true,
            custo_t: 200,
            capacidade: "bg_mapa",
            reescrita: shim("definir_controle_ppu"),
            observacao: "bits de NMI/sprite/pattern/NT viram LCDC + sombras; sincroniza loopy"
                .to_string(),
        },
        DefinirMascaraPpu => Avaliacao {
            cabe: true,
            custo_t: 120,
            capacidade: "bg_mapa",
            reescrita: shim("definir_mascara_ppu"),
            observacao: "render BG/sprites vira LCDC; split não apaga a apresentação".to_string(),
        },
        LerEstadoPpu => Avaliacao {
            cabe: true,
            custo_t: 90,
            capacidade: "interrupcoes",
            reescrita: shim("ler_estado_ppu"),
            observacao: "vblank travado + sprite 0 aproximado (LY + leituras virtuais)".to_string(),
        },
        AcessarOam => Avaliacao {
            cabe: true,
            custo_t: 90,
            capacidade: "sprites",
            reescrita: shim("acessar_oam"),
            observacao: "sombra OAM do NES; conversão de formato na apresentação".to_string(),
        },
        DefinirRolagem => Avaliacao {
            cabe: true,
            custo_t: 240,
            capacidade: "bg_mapa",
            reescrita: shim("definir_rolagem"),
            observacao: "latch X/Y do loopy -> SCX/SCY + origem da janela; geometria é política"
                .to_string(),
        },
        DefinirEnderecoVram => Avaliacao {
            cabe: true,
            custo_t: 180,
            capacidade: "vram_bancos",
            reescrita: shim("definir_endereco_vram"),
            observacao: "latch alto/baixo; segunda escrita faz v=t (split por sprite 0)".to_string(),
        },
        AcessarVram => Avaliacao {
            cabe: true,
            custo_t: 260,
            capacidade: "vram_bancos",
            reescrita: shim("acessar_vram"),
            observacao: "byte na sombra da nametable/paleta + marcas de sujeira; GDMA no VBlank"
                .to_string(),
        },
        EscritaApu(registrador) => {
            let canal = match registrador {
                0x4000..=0x4003 => "som_ch1",
                0x4004..=0x4007 => "som_ch2",
                0x4008..=0x400b => "som_ch3",
                0x400c..=0x400f => "som_ch4",
                _ => "som_ch1",
            };
            Avaliacao {
                cabe: true,
                custo_t: 320,
                capacidade: canal,
                reescrita: shim(&format!("escrever_apu_{registrador:04x}")),
                observacao: "sombra $4000-$401F + conversão de período/envelope do canal"
                    .to_string(),
            }
        }
        LerEstadoApu => Avaliacao {
            cabe: true,
            custo_t: 80,
            capacidade: "som_ch1",
            reescrita: shim("ler_estado_apu"),
            observacao: "sombra do $4015 (length counters não são lidos de volta)".to_string(),
        },
        TransferirOam => Avaliacao {
            cabe: false,
            custo_t: 2_200,
            capacidade: "sprites",
            reescrita: Some(Reescrita::CorteSprites { de: 64, para: 40 }),
            observacao: "64 sprites do NES não cabem nos 40 do GBC: política de corte obrigatória; \
                         cópia da página + conversão + DMA FF46 na apresentação"
                .to_string(),
        },
        LerJoypad(porta) => Avaliacao {
            cabe: true,
            custo_t: 90,
            capacidade: "interrupcoes",
            reescrita: shim(&format!("ler_joypad_{porta}")),
            observacao: "shift register amostrado uma vez por VBlank".to_string(),
        },
        EscritaJoypad => Avaliacao {
            cabe: true,
            custo_t: 80,
            capacidade: "interrupcoes",
            reescrita: shim("escrever_joypad"),
            observacao: "latch/strobe do joypad".to_string(),
        },
        AcessoDinamico => Avaliacao {
            cabe: true,
            custo_t: 220,
            capacidade: "wram_bancos",
            reescrita: None,
            observacao: "endereço calculado: atalhos inline RAM/SRAM/ROM; dispositivo vai pela \
                         rotina genérica de mapa (rede de segurança, não caminho principal)"
                .to_string(),
        },
        EscritaMapper => Avaliacao {
            cabe: true,
            custo_t: 160,
            capacidade: "mbc5_bancos",
            reescrita: shim("escrever_mapper"),
            observacao: "UxROM: estado do banco PRG + tabela do despachante por banco (MBC5); \
                         CNROM: reconversao do banco CHR de 8 KiB para a VRAM (LCD desligada, \
                         nao e troca no meio da varredura); MMC1: so oraculo/IR nesta etapa"
                .to_string(),
        },
        Nenhum => Avaliacao {
            cabe: true,
            custo_t: 0,
            capacidade: "wram_bancos",
            reescrita: None,
            observacao: "sem efeito de dispositivo".to_string(),
        },
    }
}

/// Custo estimado de acessar uma fonte no código rebaixado (T).
fn custo_fonte(fonte: Fonte) -> u32 {
    match fonte {
        Fonte::Imediato(_) => 8,
        Fonte::Acumulador => 4,
        Fonte::PaginaZero(_) => 20,     // ld hl,imm + ld a,(hl)
        Fonte::PaginaZeroX(_) | Fonte::PaginaZeroY(_) => 32,
        Fonte::Absoluto(endereco) => {
            if endereco < 0x2000 || (0x6000..0x8000).contains(&endereco) {
                20
            } else if endereco >= 0x8000 {
                56 // ROM na WRAM: troca FF70 inline com DI/EI
            } else {
                24 // o efeito paga o shim à parte
            }
        }
        Fonte::AbsolutoX(base) | Fonte::AbsolutoY(base) => {
            if base >= 0x8000 {
                96 // endereço efetivo + leitura de ROM
            } else {
                44
            }
        }
        Fonte::IndiretoX(_) => 72,
        Fonte::IndiretoY(_) => 132, // ponteiro + soma + leitura dinâmica
    }
}

fn custo_destino(destino: Destino) -> u32 {
    custo_fonte(destino.como_fonte())
}

/// Custo estimado em T de executar um nó da IR rebaixado, caminho típico
/// (sem fronteira de NMI; a fronteira é contada por bloco/quadro à
/// parte em [`custo_por_quadro`]).
pub fn custo_no(no: &NoSemantico) -> u32 {
    let efeito = avaliar_efeito(no.efeito).custo_t;
    let base = match no.operacao {
        Operacao::Carregar(_, fonte) => 4 + custo_fonte(fonte),
        Operacao::Armazenar(_, destino) => 4 + custo_destino(destino),
        Operacao::Transferir { .. } => 8,
        Operacao::TransferirParaPilha | Operacao::TransferirDaPilha => 28,
        Operacao::SomarComCarry(fonte) | Operacao::SubtrairComCarry(fonte) => {
            // C/V materializados; N/Z preguiçoso no bloco.
            110 + custo_fonte(fonte)
        }
        Operacao::ELogico(fonte) | Operacao::OuLogico(fonte) | Operacao::OuExclusivo(fonte) => {
            12 + custo_fonte(fonte)
        }
        Operacao::Comparar(_, fonte) => 60 + custo_fonte(fonte), // NZC materializados
        Operacao::TestarBits(fonte) => 80 + custo_fonte(fonte),
        Operacao::DeslocarEsquerda(alvo)
        | Operacao::DeslocarDireita(alvo)
        | Operacao::RotacionarEsquerda(alvo)
        | Operacao::RotacionarDireita(alvo) => match alvo {
            AlvoDeslocamento::Acumulador => 60,
            AlvoDeslocamento::Memoria(destino) => 90 + custo_destino(destino),
        },
        Operacao::IncrementarMemoria(destino) | Operacao::DecrementarMemoria(destino) => {
            50 + custo_destino(destino)
        }
        Operacao::IncrementarRegistrador(_) | Operacao::DecrementarRegistrador(_) => 8,
        Operacao::EmpilharA | Operacao::EmpilharStatus => 56,
        Operacao::DesempilharA | Operacao::DesempilharStatus => 56,
        Operacao::DesviarSe { condicao, .. } => match condicao {
            Condicao::Igual | Condicao::Diferente | Condicao::Negativo
            | Condicao::PositivoOuZero => 48, // materializa N/Z da saída + bit + salto
            _ => 28,
        },
        Operacao::Saltar(_) => 16,
        Operacao::SaltarIndireto(_) => 320, // despachante com cache
        Operacao::Chamar(_) => 170,         // empilha retorno + salto (+fronteira)
        Operacao::Retornar => 300,          // desempilha + despachante
        Operacao::RetornarInterrupcao => 380,
        Operacao::Interromper => 280,
        Operacao::LimparCarry
        | Operacao::DefinirCarry
        | Operacao::LimparDecimal
        | Operacao::DefinirDecimal
        | Operacao::PermitirInterrupcoes
        | Operacao::InibirInterrupcoes
        | Operacao::LimparEstouro => 8,
        Operacao::SemOperacao => 4,
    };
    // Acesso dinâmico já inclui a rotina genérica no custo do efeito;
    // efeito estático soma o shim. Nenhum soma zero.
    base + efeito
}

/// Avaliação de um bloco básico inteiro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustoBloco {
    pub inicio: u16,
    pub nos: usize,
    pub custo_t: u32,
    pub reescritas: Vec<Reescrita>,
}

/// Detecta padrões reescrevíveis num bloco e soma o custo dos nós.
pub fn avaliar_bloco(bloco: &BlocoSemantico) -> CustoBloco {
    let mut reescritas = Vec::new();
    // Par de latch ($2005/$2006) escrito em sequência no mesmo bloco:
    // fundível numa chamada só SE o latch estiver provado em w=0 na
    // entrada (leitura de $2002 dominante). Sem a prova, é proposta.
    for par in bloco.nos.windows(2) {
        let (a, b) = (par[0].efeito, par[1].efeito);
        if a == b
            && matches!(
                a,
                EfeitoClassificado::DefinirRolagem | EfeitoClassificado::DefinirEnderecoVram
            )
        {
            reescritas.push(Reescrita::FundirEscritas(format!(
                "par de latch em ${:04X} (exige prova de w=0 na entrada)",
                par[0].endereco
            )));
        }
    }
    // Laço de cópia: escrita em $2007 dentro de bloco que desvia para
    // trás (o bloco é corpo de laço) — candidato a bloco desenrolado;
    // HDMA direto não serve porque a fonte é a lógica do jogo, não um
    // buffer pronto, e o destino é a sombra, não a VRAM.
    let escreve_vram = bloco
        .nos
        .iter()
        .any(|no| no.efeito == EfeitoClassificado::AcessarVram);
    let desvia_para_tras = bloco.nos.iter().any(|no| match no.operacao {
        Operacao::DesviarSe { destino, .. } => destino <= no.endereco,
        _ => false,
    });
    if escreve_vram && desvia_para_tras {
        reescritas.push(Reescrita::LacoCopiaParaBloco { bytes: 0 });
    }
    if bloco
        .nos
        .iter()
        .any(|no| no.efeito == EfeitoClassificado::TransferirOam)
    {
        reescritas.push(Reescrita::CorteSprites { de: 64, para: 40 });
    }
    CustoBloco {
        inicio: bloco.inicio,
        nos: bloco.nos.len(),
        custo_t: bloco.nos.iter().map(custo_no).sum(),
        reescritas,
    }
}

/// Custo estimado da apresentação de um quadro (materialização da
/// 0.5.5): janela BG 20×18 tiles + atributos copiada para buffer e
/// enviada por GDMA, faixa Window, paletas, OAM convertida + DMA.
/// É estimativa do caminho completo (tudo sujo); quadros só-rolagem
/// custam bem menos — o relatório declara os dois.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustoApresentacao {
    pub janela_tiles_t: u32,
    pub janela_atributos_t: u32,
    pub gdma_t: u32,
    pub faixa_window_t: u32,
    pub paletas_t: u32,
    pub oam_t: u32,
    pub total_t: u32,
}

pub fn custo_apresentacao() -> CustoApresentacao {
    // Janela incremental (etapa 4): com a origem igual, só os tiles
    // sujos são reaplicados; cópia completa só quando a origem muda
    // ou a lista estoura. Amortizado medido no perfil.
    let janela_tiles_t = 6_000;
    let janela_atributos_t = 4_000;
    // GDMA (etapa 5, custo real): janela 608 B só quando o buffer
    // muda, atributos 608 B quando sujos, faixa até 960 B + mapa/
    // atributos 192 B quando o conteúdo muda. Amortizado típico
    // (janela + 1 linha da faixa): (38+20) blocos × 64 T em
    // velocidade dupla (32 dots/bloco; a CPU dobra, o DMA não).
    let gdma_t = (38 + 20) * 64;
    // Faixa: renderização comprimida quando o placar/logo muda
    // (amortizado; nem todo quadro re-renderiza).
    let faixa_window_t = 6_000;
    // Paletas (etapa 5): só os slots sujos, ~80 T por cor; típico
    // 0-4 cores por quadro. O laço antigo das 64 cores (~11,5 mil
    // T) não existe mais.
    let paletas_t = 4 * 80;
    // Conversão 64->40 sprites (tabela de atributo, etapa 4) +
    // DMA de OAM real (640 dots = 1280 T em dupla).
    let oam_t = 64 * 140 + 1280;
    CustoApresentacao {
        janela_tiles_t,
        janela_atributos_t,
        gdma_t,
        faixa_window_t,
        paletas_t,
        oam_t,
        total_t: janela_tiles_t
            + janela_atributos_t
            + gdma_t
            + faixa_window_t
            + paletas_t
            + oam_t,
    }
}

/// Custo em dots da apresentação dentro do VBlank, para a decisão
/// de adiamento da ISR (etapa 5). `faixa_linhas` = linhas da
/// faixa a transferir (0-3, 320 B cada), `mapa_faixa` = mapa/
/// atributos da faixa (192 B), `janela`/`atributos_janela` =
/// GDMA de 608 B cada, `cores_paleta` = slots sujos (~40 dots
/// por cor no laço da ISR em velocidade dupla), `oam` = DMA FF46.
/// Retorna (dots, cabe_no_vblank). A ISR adia atributos da janela
/// quando faixa ≥2 linhas, ou faixa ≥1 com paleta suja, e adia a
/// janela quando faixa cheia + paleta — os casos em que esta soma
/// passaria de [`VBLANK_DOTS`].
pub fn custo_vblank_dots(
    faixa_linhas: u32,
    mapa_faixa: bool,
    janela: bool,
    atributos_janela: bool,
    cores_paleta: u32,
    oam: bool,
) -> (u32, bool) {
    let mut dots = 0;
    if oam {
        dots += DMA_OAM_DOTS;
    }
    dots += cores_paleta * 40;
    dots += faixa_linhas.min(3) * 20 * GDMA_DOTS_POR_BLOCO;
    if mapa_faixa {
        dots += 12 * GDMA_DOTS_POR_BLOCO;
    }
    if janela {
        dots += 38 * GDMA_DOTS_POR_BLOCO;
    }
    if atributos_janela {
        dots += 38 * GDMA_DOTS_POR_BLOCO;
    }
    (dots, dots <= VBLANK_DOTS)
}

/// Custo estimado por quadro de lógica, contra o orçamento.
#[derive(Clone, Debug, PartialEq)]
pub struct CustoQuadro {
    /// Código do jogo rebaixado (trace × custo por nó).
    pub codigo_t: u64,
    /// Apresentação (materialização) por quadro.
    pub apresentacao_t: u64,
    pub total_t: u64,
    pub orcamento_t: u64,
    /// Quanto passa do orçamento (0 se couber).
    pub estoura_por_t: u64,
    /// Quadros de lógica/s que o custo estimado implica.
    pub quadros_logica_estimados: f64,
    /// Efeitos que não cabem como estão (ex.: sprites 64→40).
    pub nao_cabem: Vec<String>,
    /// Contagem de reescritas propostas por tipo.
    pub reescritas: BTreeMap<String, usize>,
}

/// A conversa inteira: programa elevado + trace do oráculo → custo por
/// quadro estimado e onde estoura.
pub fn custo_por_quadro(
    programa: &ProgramaElevado,
    trace: &Trace,
    quadros: u64,
) -> CustoQuadro {
    let quadros = quadros.max(1);
    let mut codigo_total: u128 = 0;
    // Contagem qualificada por banco (etapa 8); trace antigo sem
    // banco cai na contagem so-endereco.
    let contagem_banco: Vec<((u16, u16), u64)> = if trace.contagem_banco.is_empty() {
        trace
            .contagem
            .iter()
            .map(|(endereco, contagem)| ((0, *endereco), *contagem))
            .collect()
    } else {
        trace
            .contagem_banco
            .iter()
            .map(|(identidade, contagem)| (*identidade, *contagem))
            .collect()
    };
    // Lacos de espera pelo VBlank (BIT $2002 / BPL de volta, ou JMP
    // para si mesmo) sao espera, nao trabalho: no oraculo giram
    // milhares de vezes por quadro e inflariam a estimativa. O
    // rebaixador poe fronteira de NMI na cabeca desses lacos.
    let mut espera: std::collections::BTreeSet<(u16, u16)> = Default::default();
    for bloco in &programa.blocos {
        for par in bloco.nos.windows(2) {
            let (leitura, desvio) = (&par[0], &par[1]);
            if leitura.efeito == EfeitoClassificado::LerEstadoPpu
                && matches!(desvio.operacao, Operacao::DesviarSe { destino, .. } if destino == leitura.endereco)
            {
                espera.insert((leitura.banco, leitura.endereco));
                espera.insert((desvio.banco, desvio.endereco));
            }
        }
    }
    for ((banco, endereco), contagem) in &contagem_banco {
        if espera.contains(&(*banco, *endereco)) {
            continue;
        }
        let no = if trace.contagem_banco.is_empty() {
            programa.no_em(*endereco)
        } else {
            programa.no_em_banco(*banco, *endereco)
        };
        if let Some(no) = no {
            // Laço de espera (JMP para si mesmo, ex.: $F291 do
            // Antarctic) é espera pelo NMI, não trabalho: no oráculo
            // ele gira milhares de vezes por quadro e inflava a
            // estimativa em ~50%. Calibrado contra o perfil medido
            // da etapa 4 (espera separada do trabalho).
            if matches!(no.operacao, crate::ir_semantica::Operacao::Saltar(destino) if destino == no.endereco) {
                continue;
            }
            codigo_total += custo_no(no) as u128 * *contagem as u128;
        }
    }
    let codigo_t = (codigo_total / quadros as u128) as u64;
    let apresentacao_t = custo_apresentacao().total_t as u64;
    let total_t = codigo_t + apresentacao_t;
    let orcamento_t = ORCAMENTO_T_POR_QUADRO as u64;

    let mut nao_cabem = Vec::new();
    let mut reescritas: BTreeMap<String, usize> = BTreeMap::new();
    for bloco in &programa.blocos {
        for no in &bloco.nos {
            let avaliacao = avaliar_efeito(no.efeito);
            if !avaliacao.cabe {
                let texto = format!(
                    "${:04X}: {} — {}",
                    no.endereco,
                    no.efeito.descrever(),
                    avaliacao.observacao
                );
                if !nao_cabem.contains(&texto) {
                    nao_cabem.push(texto);
                }
            }
        }
        for reescrita in avaliar_bloco(bloco).reescritas {
            let chave = match &reescrita {
                Reescrita::ShimEspecifico(_) => "shim_especifico",
                Reescrita::FundirEscritas(_) => "fundir_escritas",
                Reescrita::LacoCopiaParaBloco { .. } => "laco_copia_para_bloco",
                Reescrita::CorteSprites { .. } => "corte_sprites",
                Reescrita::HudParaWindow => "hud_para_window",
                Reescrita::FlagsPreguicosas => "flags_preguicosas",
            };
            *reescritas.entry(chave.to_string()).or_default() += 1;
        }
    }

    CustoQuadro {
        codigo_t,
        apresentacao_t,
        total_t,
        orcamento_t,
        estoura_por_t: total_t.saturating_sub(orcamento_t),
        // 8.388.608 T/s divididos pelo custo de um quadro de lógica,
        // com teto na cadência do NES: caber no orçamento não acelera
        // o jogo além dos ~60,1 quadros/s do NMI.
        quadros_logica_estimados: (8_388_608.0 / total_t.max(1) as f64).min(60.0988),
        nao_cabem,
        reescritas,
    }
}

impl CustoQuadro {
    pub fn resumo(&self) -> String {
        let mut texto = format!(
            "custo estimado por quadro de logica: codigo {} T + apresentacao {} T = {} T \
             contra orcamento de {} T (velocidade dupla); {} -> ~{:.1} quadros de logica/s estimados",
            self.codigo_t,
            self.apresentacao_t,
            self.total_t,
            self.orcamento_t,
            if self.estoura_por_t > 0 {
                format!("ESTOURA por {} T", self.estoura_por_t)
            } else {
                "cabe no orcamento".to_string()
            },
            self.quadros_logica_estimados
        );
        if !self.nao_cabem.is_empty() {
            texto.push_str(&format!(
                "\nefeitos que nao cabem como estao ({}): {}",
                self.nao_cabem.len(),
                self.nao_cabem.join("; ")
            ));
        }
        if !self.reescritas.is_empty() {
            let lista: Vec<String> = self
                .reescritas
                .iter()
                .map(|(tipo, n)| format!("{tipo} x{n}"))
                .collect();
            texto.push_str(&format!("\nreescritas propostas: {}", lista.join(", ")));
        }
        texto
    }
}

/// Política de corte de sprites 64→40: quantos manter e o que declarar.
pub fn politica_corte_sprites(visiveis_no_nes: usize) -> (usize, String) {
    let manter = visiveis_no_nes.min(40);
    if visiveis_no_nes <= 40 {
        (
            manter,
            format!("{visiveis_no_nes} sprites visiveis cabem nos 40 do GBC"),
        )
    } else {
        (
            manter,
            format!(
                "{visiveis_no_nes} sprites visiveis nao cabem: manter 40 por prioridade \
                 (ordem da OAM, escondidos fora), cortar {}",
                visiveis_no_nes - 40
            ),
        )
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ir_semantica::Registrador;
    use descobrir::TipoAresta;

    #[test]
    fn catalogo_cobre_o_desenho_3_2() {
        let nomes: Vec<&str> = catalogo().iter().map(|c| c.nome).collect();
        for esperado in [
            "bg_mapa",
            "window_faixa",
            "sprites",
            "sprites_por_linha",
            "gdma",
            "hdma",
            "paletas_rgb555",
            "vram_bancos",
            "wram_bancos",
            "mbc5",
            "som_ch1",
            "som_ch2",
            "som_ch3",
            "som_ch4",
            "velocidade_dupla",
        ] {
            assert!(nomes.contains(&esperado), "falta {esperado} no catalogo");
        }
        let sprites = catalogo().into_iter().find(|c| c.nome == "sprites").unwrap();
        assert_eq!(sprites.limite, 40);
        let por_linha = catalogo()
            .into_iter()
            .find(|c| c.nome == "sprites_por_linha")
            .unwrap();
        assert_eq!(por_linha.limite, 10);
    }

    #[test]
    fn dma_oam_nao_cabe_sem_corte() {
        let avaliacao = avaliar_efeito(EfeitoClassificado::TransferirOam);
        assert!(!avaliacao.cabe);
        assert_eq!(
            avaliacao.reescrita,
            Some(Reescrita::CorteSprites { de: 64, para: 40 })
        );
        let (manter, texto) = politica_corte_sprites(64);
        assert_eq!(manter, 40);
        assert!(texto.contains("cortar 24"));
        assert_eq!(politica_corte_sprites(12).0, 12);
    }

    #[test]
    fn efeito_estatico_tem_shim_especifico() {
        for efeito in [
            EfeitoClassificado::DefinirMascaraPpu,
            EfeitoClassificado::DefinirControlePpu,
            EfeitoClassificado::DefinirRolagem,
            EfeitoClassificado::AcessarVram,
            EfeitoClassificado::EscritaApu(0x4003),
            EfeitoClassificado::LerJoypad(0),
        ] {
            let avaliacao = avaliar_efeito(efeito);
            assert!(avaliacao.cabe, "{efeito:?}");
            assert!(
                matches!(avaliacao.reescrita, Some(Reescrita::ShimEspecifico(_))),
                "{efeito:?} sem shim especifico"
            );
            assert!(avaliacao.custo_t > 0);
        }
        // Dinâmico é a exceção declarada: sem shim, rede de segurança.
        let dinamico = avaliar_efeito(EfeitoClassificado::AcessoDinamico);
        assert!(dinamico.reescrita.is_none());
    }

    fn no(endereco: u16, operacao: Operacao, efeito: EfeitoClassificado) -> NoSemantico {
        NoSemantico {
            banco: 1,
            endereco,
            operacao,
            efeito,
            tamanho: 3,
            ciclos_base: 4,
            ciclo_extra_pagina: false,
        }
    }

    #[test]
    fn bloco_detecta_par_de_latch_e_laco_de_copia() {
        let bloco = BlocoSemantico {
            banco: 1,
            inicio: 0xc000,
            nos: vec![
                no(
                    0xc000,
                    Operacao::Armazenar(Registrador::A, Destino::Absoluto(0x2006)),
                    EfeitoClassificado::DefinirEnderecoVram,
                ),
                no(
                    0xc003,
                    Operacao::Armazenar(Registrador::A, Destino::Absoluto(0x2006)),
                    EfeitoClassificado::DefinirEnderecoVram,
                ),
                no(
                    0xc006,
                    Operacao::Armazenar(Registrador::A, Destino::Absoluto(0x2007)),
                    EfeitoClassificado::AcessarVram,
                ),
                no(
                    0xc009,
                    Operacao::DesviarSe {
                        condicao: Condicao::Diferente,
                        destino: 0xc006,
                    },
                    EfeitoClassificado::Nenhum,
                ),
            ],
            sucessores: vec![(TipoAresta::DesvioTomado, (1, 0xc006))],
        };
        let custo = avaliar_bloco(&bloco);
        assert!(custo.custo_t > 0);
        assert!(custo
            .reescritas
            .iter()
            .any(|r| matches!(r, Reescrita::FundirEscritas(_))));
        assert!(custo
            .reescritas
            .iter()
            .any(|r| matches!(r, Reescrita::LacoCopiaParaBloco { .. })));
    }

    #[test]
    fn vblank_tem_prazo_e_adiamento_cabe() {
        // Pior caso sem adiamento estoura os 4560 dots: é o defeito
        // que a etapa 5 corrigiu (paleta ignorada, sprite rasgado).
        let (dots, cabe) = custo_vblank_dots(3, true, true, true, 32, true);
        assert!(!cabe && dots > VBLANK_DOTS, "{dots} dots");
        // Com o adiamento da ISR (atributos e janela esperam):
        let (dots, cabe) = custo_vblank_dots(3, true, false, false, 32, true);
        assert!(cabe, "{dots} dots");
        // Quadro comum da partida: OAM + janela + 1 linha da faixa.
        let (dots, cabe) = custo_vblank_dots(1, false, true, false, 0, true);
        assert!(cabe, "{dots} dots");
        assert_eq!(VBLANK_DOTS, 4560);
        assert_eq!(GDMA_DOTS_POR_BLOCO, 32);
    }

    #[test]
    fn apresentacao_soma_componentes() {
        let custo = custo_apresentacao();
        assert_eq!(
            custo.total_t,
            custo.janela_tiles_t
                + custo.janela_atributos_t
                + custo.gdma_t
                + custo.faixa_window_t
                + custo.paletas_t
                + custo.oam_t
        );
        assert!(custo.total_t < ORCAMENTO_T_POR_QUADRO);
    }
}
