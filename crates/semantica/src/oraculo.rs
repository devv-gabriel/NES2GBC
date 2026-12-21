// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Oráculo da máquina semântica: modelo executável fiel de NES mapper 0
//! (CPU 6502 oficial completa + PPU + APU) rodando no PC, sem limite de
//! tempo real. Produz a verdade de referência por quadro
//! ([`QuadroReferencia`]) e o [`Trace`] de execução.
//!
//! # Fronteira de quadro
//!
//! Um quadro fecha na entrada do scanline pré-render (261), dot 0 — ou
//! seja, a referência de um quadro inclui o período de vblank
//! (scanlines 241–260) e os efeitos do handler de NMI daquele vblank.
//! [`Oraculo::quadros_completos`] conta essas fronteiras já cruzadas pelo
//! relógio da PPU; [`Oraculo::executar_quadro`] roda a CPU até cruzar a
//! próxima e fecha a referência. O interpretador da IR usa o mesmo
//! barramento e o mesmo relógio ([`Oraculo::avancar_ciclos`]), de modo
//! que a fronteira é idêntica dos dois lados do diferencial.
//!
//! # Modelo de tempo (aproximações documentadas)
//!
//! - Ordem de fase da instrução (contrato com o interpretador da IR):
//!   avança-se `ciclos_base` no relógio (PPU a 3 dots/ciclo, APU a
//!   1 ciclo/ciclo), executam-se os efeitos no barramento, e avança-se
//!   o restante (extras de página/desvio + DMA). Isso aproxima o
//!   acesso ao barramento do último ciclo da instrução, como no
//!   hardware, e é o que permite ao loop `LDA $2002 / BPL` do Antarctic
//!   Adventure enxergar a flag de vblank que subiu durante a própria
//!   leitura: com efeitos-antes-do-relógio, o handler de NMI sempre
//!   limparia $2002 antes do loop ver a flag e o jogo travaria para
//!   sempre. Efeitos de uma instrução que cruza a fronteira de quadro
//!   caem no quadro que fecha. O interpretador da IR deve seguir a
//!   mesma ordem de fase para o diferencial não ver diferença.
//! - Interrupções são amostradas no fim da instrução: NMI pendente ou
//!   IRQ com I=0 é atendido antes da próxima instrução (7 ciclos). Não
//!   há o atraso de um ciclo de CLI/SEI/PLP/RTI nem o sequestro de BRK
//!   por NMI; a corrida de leitura de $2002 no dot exato do vblank
//!   também não é modelada.
//! - DMA de OAM copia os 256 bytes na escrita em $4014 (fonte lida sem
//!   efeitos colaterais registrados) e devolve 513/514 ciclos conforme a
//!   paridade dos ciclos de CPU já avançados, via
//!   [`Oraculo::ciclos_dma_pendentes`]; quem chama soma esses ciclos ao
//!   avanço de relógio. A CPU do oráculo faz isso sozinha.
//! - RMW (ASL/INC/etc. em memória) faz uma única escrita, sem a escrita
//!   fictícia do valor original que o hardware faz.
//! - Opcode ilegal é pânico com endereço e código: no oráculo ele é
//!   evidência de execução em dado, não instrução a emular.
//!
//! # PPU
//!
//! Registradores $2000–$2007 com espelhos, loopy v/t/x/w completos
//! (incremento 1/32, latch compartilhado $2005/$2006, buffer de leitura
//! de $2007 com leitura imediata de paleta, espelhos de paleta
//! $3F10/14/18/1C), nametables físicas de 2 KiB (4 KiB em quatro telas)
//! com espelhamento horizontal/vertical, CHR ROM ou RAM, OAM de 256 B,
//! timing de 262 scanlines × 341 dots, vblank no scanline 241 dot 1,
//! limpeza de flags no 261 dot 1, NMI por borda e ao habilitar durante
//! o vblank, e pulo do dot 340 do pré-render em quadro ímpar com
//! renderização ligada. Os incrementos loopy de renderização (X a cada
//! 8 dots, Y no dot 256, cópia horizontal no 257, cópia vertical nos
//! dots 280–304 do pré-render) são executados.
//!
//! Sprite 0 hit é calculado por sobreposição real de pixels opacos
//! fundo×sprite 0, pré-calculado no início de cada scanline visível a
//! partir de VRAM/OAM/rolagem daquele momento (respeita máscara de
//! coluna esquerda $2001 bits 1/2, x=255 sem hit, altura 8×16 e
//! espelhamentos do sprite); a flag sobe no dot do pixel que colide.
//! Mudanças de rolagem/máscara no meio do scanline não recalculam a
//! linha. Overflow de sprite é simplificado: flag sobe no início do
//! scanline se mais de 8 sprites o alcançam, sem o bug de avaliação do
//! hardware. Escrita em $2004 durante a renderização apenas grava e
//! incrementa OAMADDR (sem a corrupção do hardware). Leitura de
//! registrador só-escrita devolve o último valor do barramento (open
//! bus simplificado, sem decaimento).
//!
//! # APU
//!
//! Registradores $4000–$4017 armazenados e gerando
//! [`Efeito::EscritaApu`]; length counters dos 4 canais com a tabela
//! real, envelopes de decay (pulsos e ruído) e contador linear do
//! triângulo relógio a relógio nos quartos de frame, frame counter de
//! 4/5 passos com IRQ no modo 4 (flag em $4015, limpa na leitura e ao
//! escrever $4017 com bit 6), $4015 leitura/escrita com zeramento de
//! length ao desabilitar, sweep apenas armazenado (não altera período).
//! DMC: registradores armazenados, sem busca de amostras e sem IRQ
//! (o Antarctic Adventure não usa). A escrita em $4017 reinicia o frame
//! counter de imediato (sem o atraso de 3/4 ciclos do hardware); no
//! modo 5 passos ela dispara quarto+meio frame na hora, como o
//! hardware. Joypads $4016/$4017 com shift registers e latch; joypad 2
//! sempre sem botões.
//!
//! # Estado inicial
//!
//! Reset determinístico: RAM/VRAM/OAM/paleta zeradas (o hardware real
//! tem padrão de power-up; aqui vale o zero para o diferencial ser
//! reproduzível), A=X=Y=0, SP=$FD, P=$24 (I=1, U=1), PC=vetor de reset,
//! PPU no scanline 261 dot 0, e o relógio avança os ~7 ciclos do reset
//! antes do quadro 0 (esses ciclos não entram em
//! `ciclos_cpu_no_quadro` do primeiro quadro).

use crate::apresentacao::EventoApresentacao;
use crate::{Efeito, QuadroReferencia, Trace};
use ines::{Espelhamento, Rom};
use mos6502::{decodificar, Instrucao, Mnemonico, ModoEndereco};

// ---------------------------------------------------------------------------
// Espelhamento efetivo: vem do perfil resolvido (etapa 9). O Antarctic
// Adventure forca vertical pelo perfil de jogo (CRC32), nao mais por
// excecao replicada aqui e no gerador.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// PPU
// ---------------------------------------------------------------------------

struct Ppu {
    controle: u8, // $2000
    mascara: u8,  // $2001
    vblank: bool,
    sprite0_hit: bool,
    overflow: bool,
    oam_endereco: u8,
    oam: Box<[u8; 256]>,
    /// Registradores loopy: v (atual), t (temporário), x (rolagem fina
    /// horizontal), w (latch de escrita compartilhado $2005/$2006).
    v: u16,
    t: u16,
    x: u8,
    w: bool,
    buffer_leitura: u8,
    paleta: [u8; 32],
    /// Nametables físicas: 2 KiB (horizontal/vertical) ou 4 KiB (quatro
    /// telas).
    nametables: Vec<u8>,
    espelhamento: Espelhamento,
    /// CHR ROM inteira (todos os bancos) ou CHR RAM (8 KiB zerada).
    chr: Vec<u8>,
    chr_ram: bool,
    /// Deslocamentos (bytes) dos bancos CHR de 4 KiB mapeados em
    /// $0000/$1000 da PPU (etapa 8: CNROM troca 8 KiB, MMC1 troca
    /// 4+4 ou 8 KiB). Quem escreve e o mapper do oraculo.
    chr_desloc_baixo: usize,
    chr_desloc_alto: usize,
    /// MMC1 tela unica: Some(0/1) forca todas as nametables na
    /// fisica indicada, ignorando o espelhamento do cabecalho.
    tela_unica: Option<u16>,
    scanline: u16, // 0..=261
    dot: u16,      // 0..=340
    quadro_impar: bool,
    nmi_pendente: bool,
    /// Último valor que passou pelo barramento da CPU (open bus).
    ultimo_barramento: u8,
    /// Primeiro x (0..=254) em que fundo e sprite 0 colidem no scanline
    /// corrente, pré-calculado no início dele.
    hit_sprite0_x: Option<u16>,
    eventos_apresentacao: Vec<EventoApresentacao>,
    coletar_eventos: bool,
}

impl Ppu {
    fn novo(rom: &Rom, espelhamento: Espelhamento) -> Ppu {
        let tamanho_nt = if espelhamento == Espelhamento::QuatroTelas {
            4096
        } else {
            2048
        };
        let (chr, chr_ram) = if rom.chr.is_empty() {
            (vec![0u8; 8192], true)
        } else {
            (rom.chr.clone(), false)
        };
        Ppu {
            chr_desloc_baixo: 0,
            chr_desloc_alto: 4096,
            tela_unica: None,
            controle: 0,
            mascara: 0,
            vblank: false,
            sprite0_hit: false,
            overflow: false,
            oam_endereco: 0,
            oam: Box::new([0; 256]),
            v: 0,
            t: 0,
            x: 0,
            w: false,
            buffer_leitura: 0,
            paleta: [0; 32],
            nametables: vec![0u8; tamanho_nt],
            espelhamento,
            chr,
            chr_ram,
            scanline: 261,
            dot: 0,
            quadro_impar: false,
            nmi_pendente: false,
            ultimo_barramento: 0,
            hit_sprite0_x: None,
            eventos_apresentacao: Vec::new(),
            coletar_eventos: false,
        }
    }

    fn renderizando(&self) -> bool {
        self.mascara & 0x18 != 0
    }

    fn deslocamento_chr(&self, endereco: u16) -> usize {
        if endereco < 0x1000 {
            self.chr_desloc_baixo + endereco as usize
        } else {
            self.chr_desloc_alto + (endereco - 0x1000) as usize
        }
    }

    fn ler_vram(&self, endereco: u16) -> u8 {
        let endereco = endereco & 0x3fff;
        match endereco {
            0x0000..=0x1fff => self.chr[self.deslocamento_chr(endereco)],
            0x2000..=0x3eff => {
                let indice = (endereco - 0x2000) & 0x0fff;
                self.nametables[self.indice_fisico_nt(indice)]
            }
            _ => self.ler_paleta(endereco),
        }
    }

    fn escrever_vram(&mut self, endereco: u16, valor: u8) {
        let endereco = endereco & 0x3fff;
        match endereco {
            0x0000..=0x1fff => {
                if self.chr_ram {
                    let desloc = self.deslocamento_chr(endereco);
                    self.chr[desloc] = valor;
                }
            }
            0x2000..=0x3eff => {
                let indice = (endereco - 0x2000) & 0x0fff;
                let fisico = self.indice_fisico_nt(indice);
                self.nametables[fisico] = valor;
            }
            _ => {
                let indice = Self::indice_paleta(endereco);
                self.paleta[indice] = valor & 0x3f;
            }
        }
    }

    /// Nametable lógica (0..0xFFF) → índice físico conforme espelhamento.
    fn indice_fisico_nt(&self, indice: u16) -> usize {
        if let Some(unica) = self.tela_unica {
            return unica as usize * 1024 + (indice & 0x03ff) as usize;
        }
        let banco = match self.espelhamento {
            // Horizontal: NT0=NT1 (topo), NT2=NT3 (base).
            Espelhamento::Horizontal => (indice >> 11) & 1,
            // Vertical: NT0=NT2 (esquerda), NT1=NT3 (direita).
            Espelhamento::Vertical => (indice >> 10) & 1,
            Espelhamento::QuatroTelas => return indice as usize,
        };
        (banco as usize) * 1024 + (indice & 0x03ff) as usize
    }

    fn indice_paleta(endereco: u16) -> usize {
        let mut indice = (endereco & 0x1f) as usize;
        // Espelhos: $3F10/14/18/1C são $3F00/04/08/0C.
        if indice >= 0x10 && indice % 4 == 0 {
            indice -= 0x10;
        }
        indice
    }

    fn ler_paleta(&self, endereco: u16) -> u8 {
        let valor = self.paleta[Self::indice_paleta(endereco)];
        if self.mascara & 0x01 != 0 {
            valor & 0x30 // modo tons de cinza
        } else {
            valor
        }
    }

    fn incremento_vram(&self) -> u16 {
        if self.controle & 0x04 != 0 {
            32
        } else {
            1
        }
    }

    fn escrever_registrador(&mut self, registrador: u8, valor: u8) {
        if self.coletar_eventos {
            self.eventos_apresentacao.push(EventoApresentacao::EscritaPpu {
                registrador,
                valor,
                scanline: self.scanline,
                dot: self.dot,
            });
            if registrador == 7 {
                self.eventos_apresentacao.push(EventoApresentacao::EscritaVram {
                    endereco: self.v & 0x3fff,
                    valor,
                    scanline: self.scanline,
                });
            }
        }
        match registrador {
            0 => {
                let nmi_antes = self.controle & 0x80 != 0;
                self.controle = valor;
                self.t = (self.t & 0xf3ff) | (((valor & 0x03) as u16) << 10);
                // Habilitar NMI durante o vblank gera NMI na hora.
                if !nmi_antes && valor & 0x80 != 0 && self.vblank {
                    self.nmi_pendente = true;
                }
            }
            1 => self.mascara = valor,
            2 => {} // $2002 é só leitura
            3 => self.oam_endereco = valor,
            4 => {
                self.oam[self.oam_endereco as usize] = valor;
                self.oam_endereco = self.oam_endereco.wrapping_add(1);
            }
            5 => {
                if !self.w {
                    self.x = valor & 0x07;
                    self.t = (self.t & 0xffe0) | ((valor >> 3) as u16 & 0x1f);
                } else {
                    self.t = (self.t & 0x8fff) | (((valor & 0x07) as u16) << 12);
                    self.t = (self.t & 0xfc1f) | (((valor >> 3) as u16 & 0x1f) << 5);
                }
                self.w = !self.w;
            }
            6 => {
                if !self.w {
                    self.t = (self.t & 0x00ff) | (((valor & 0x3f) as u16) << 8);
                } else {
                    self.t = (self.t & 0xff00) | valor as u16;
                    self.v = self.t;
                }
                self.w = !self.w;
            }
            _ => {
                // 7: $2007
                let endereco = self.v & 0x3fff;
                self.escrever_vram(endereco, valor);
                self.v = (self.v + self.incremento_vram()) & 0x7fff;
            }
        }
    }

    /// Lê registrador com efeito colateral. Devolve `None` para
    /// registrador só-escrita (open bus, sem efeito registrado).
    fn ler_registrador(&mut self, registrador: u8) -> Option<u8> {
        match registrador {
            2 => {
                let valor = ((self.vblank as u8) << 7)
                    | ((self.sprite0_hit as u8) << 6)
                    | ((self.overflow as u8) << 5)
                    | (self.ultimo_barramento & 0x1f);
                self.vblank = false;
                self.w = false;
                Some(valor)
            }
            4 => Some(self.oam[self.oam_endereco as usize]),
            7 => {
                let endereco = self.v & 0x3fff;
                let valor = if endereco >= 0x3f00 {
                    // Paleta lê na hora; o buffer recebe o byte "abaixo"
                    // da paleta ($3F00-$1000 = nametable espelhada).
                    let imediato = self.ler_paleta(endereco);
                    self.buffer_leitura = self.ler_vram(endereco - 0x1000);
                    imediato
                } else {
                    let atrasado = self.buffer_leitura;
                    self.buffer_leitura = self.ler_vram(endereco);
                    atrasado
                };
                self.v = (self.v + self.incremento_vram()) & 0x7fff;
                Some(valor)
            }
            _ => None,
        }
    }

    // -- loopy durante a renderização -------------------------------------

    fn incrementar_x(&mut self) {
        if self.v & 0x001f == 31 {
            self.v &= !0x001f;
            self.v ^= 0x0400; // alterna nametable horizontal
        } else {
            self.v += 1;
        }
    }

    fn incrementar_y(&mut self) {
        if self.v & 0x7000 != 0x7000 {
            self.v += 0x1000; // rolagem fina Y
        } else {
            self.v &= !0x7000;
            let mut grosso_y = (self.v & 0x03e0) >> 5;
            if grosso_y == 29 {
                grosso_y = 0;
                self.v ^= 0x0800; // alterna nametable vertical
            } else if grosso_y == 31 {
                grosso_y = 0; // sem alternar (atributo vira tile)
            } else {
                grosso_y += 1;
            }
            self.v = (self.v & !0x03e0) | (grosso_y << 5);
        }
    }

    fn copiar_horizontal(&mut self) {
        // v: ....A.. ...BCDEF <- t: ....A.. ...BCDEF
        self.v = (self.v & !0x041f) | (self.t & 0x041f);
    }

    fn copiar_vertical(&mut self) {
        // v: GHIA.BC DEF..... <- t: GHIA.BC DEF.....
        self.v = (self.v & !0x7be0) | (self.t & 0x7be0);
    }

    // -- sprite 0 hit e overflow ------------------------------------------

    fn pixel_fundo_opaco(&self, tela_x: u16) -> bool {
        if self.mascara & 0x08 == 0 {
            return false;
        }
        if tela_x < 8 && self.mascara & 0x02 == 0 {
            return false; // coluna esquerda do fundo escondida
        }
        // Origem horizontal vem de t (a cópia do dot 257 a impõe a cada
        // scanline; no dot 0, v já avançou dois tiles buscando o início
        // da linha). A origem vertical vem de v, que o incremento Y e a
        // cópia vertical mantêm na linha corrente.
        let total_x = ((self.t & 0x1f) * 8) + self.x as u16 + tela_x;
        let tile_total_x = total_x / 8;
        let nt_x = ((self.t >> 10) & 1) ^ (tile_total_x >= 32) as u16;
        let nt_y = (self.v >> 11) & 1;
        let tile_x = tile_total_x % 32;
        let tile_y = (self.v >> 5) & 0x1f;
        let base_nt = 0x2000 | (nt_y << 11) | (nt_x << 10);
        let tile = self.ler_vram(base_nt + tile_y * 32 + tile_x);
        let tabela = if self.controle & 0x10 != 0 { 0x1000 } else { 0 };
        let linha = (self.v >> 12) & 0x07;
        let endereco_padrao = tabela + tile as u16 * 16 + linha;
        let bit = 7 - (total_x % 8);
        let plano0 = self.ler_vram(endereco_padrao);
        let plano1 = self.ler_vram(endereco_padrao + 8);
        ((plano0 >> bit) & 1) | ((plano1 >> bit) & 1) != 0
    }

    /// Linha do sprite `indice` neste scanline, já com espelhamento
    /// vertical aplicado, e altura. `None` se fora do scanline.
    fn linha_sprite(&self, indice: usize) -> Option<(u16, u16)> {
        let altura: u16 = if self.controle & 0x20 != 0 { 16 } else { 8 };
        let topo = self.oam[indice * 4] as u16 + 1;
        if self.scanline < topo || self.scanline >= topo + altura {
            return None;
        }
        let mut linha = self.scanline - topo;
        if self.oam[indice * 4 + 2] & 0x80 != 0 {
            linha = altura - 1 - linha;
        }
        Some((linha, altura))
    }

    fn pixel_sprite0_opaco(&self, tela_x: u16, linha: u16, altura: u16) -> bool {
        if self.mascara & 0x10 == 0 {
            return false;
        }
        if tela_x < 8 && self.mascara & 0x04 == 0 {
            return false; // coluna esquerda dos sprites escondida
        }
        let sprite_x = self.oam[3] as u16;
        if tela_x < sprite_x || tela_x >= sprite_x + 8 {
            return false;
        }
        let coluna = tela_x - sprite_x;
        let tile = self.oam[1];
        let (tabela, tile, linha) = if altura == 16 {
            let tabela = if tile & 1 != 0 { 0x1000 } else { 0 };
            let base = tile & 0xfe;
            if linha >= 8 {
                (tabela, base + 1, linha - 8)
            } else {
                (tabela, base, linha)
            }
        } else {
            let tabela = if self.controle & 0x08 != 0 { 0x1000 } else { 0 };
            (tabela, tile, linha)
        };
        let endereco_padrao = tabela + tile as u16 * 16 + linha;
        let bit = if self.oam[2] & 0x40 != 0 {
            coluna // espelhado na horizontal
        } else {
            7 - coluna
        };
        let plano0 = self.ler_vram(endereco_padrao);
        let plano1 = self.ler_vram(endereco_padrao + 8);
        ((plano0 >> bit) & 1) | ((plano1 >> bit) & 1) != 0
    }

    /// No início de cada scanline visível: pré-calcula o primeiro pixel
    /// de colisão fundo×sprite 0 e o overflow simplificado.
    fn preparar_scanline(&mut self) {
        self.hit_sprite0_x = None;
        if !self.renderizando() {
            return;
        }
        let mut alcancados = 0u32;
        for indice in 0..64 {
            if self.linha_sprite(indice).is_some() {
                alcancados += 1;
            }
        }
        if alcancados > 8 {
            self.overflow = true;
        }
        if self.mascara & 0x18 != 0x18 {
            return; // hit exige fundo e sprites ligados
        }
        let Some((linha, altura)) = self.linha_sprite(0) else {
            return;
        };
        let sprite_x = self.oam[3] as u16;
        // x=255 nunca gera hit.
        for tela_x in sprite_x..=(sprite_x + 7).min(254) {
            if self.pixel_sprite0_opaco(tela_x, linha, altura)
                && self.pixel_fundo_opaco(tela_x)
            {
                self.hit_sprite0_x = Some(tela_x);
                return;
            }
        }
    }

    /// Avança um dot. Devolve `true` se cruzou a fronteira de quadro
    /// (entrada no scanline 261).
    fn avancar_dot(&mut self) -> bool {
        let mut fronteira = false;
        // Quadro ímpar com renderização: o dot 340 do pré-render é
        // pulado (339 -> scanline 0 dot 0).
        if self.scanline == 261
            && self.dot == 339
            && self.quadro_impar
            && self.renderizando()
        {
            self.dot = 0;
            self.scanline = 0;
            self.quadro_impar = !self.quadro_impar;
            self.preparar_scanline();
            return false;
        }
        self.dot += 1;
        if self.dot > 340 {
            self.dot = 0;
            self.scanline += 1;
            if self.scanline > 261 {
                self.scanline = 0;
                self.quadro_impar = !self.quadro_impar;
            }
            if self.scanline == 261 {
                fronteira = true;
            }
            if self.scanline < 240 {
                self.preparar_scanline();
            }
        }
        // Eventos do dot em que acabamos de entrar.
        if self.scanline == 241 && self.dot == 1 {
            self.vblank = true;
            if self.controle & 0x80 != 0 {
                self.nmi_pendente = true;
            }
        }
        if self.scanline == 261 && self.dot == 1 {
            self.vblank = false;
            self.sprite0_hit = false;
            self.overflow = false;
        }
        if self.renderizando() && (self.scanline < 240 || self.scanline == 261) {
            if (self.dot % 8 == 0 && (8..=256).contains(&self.dot))
                || self.dot == 328
                || self.dot == 336
            {
                self.incrementar_x();
            }
            if self.scanline < 240 && self.dot == 256 {
                self.incrementar_y();
            }
            if self.dot == 257 {
                self.copiar_horizontal();
            }
            if self.scanline == 261 && (280..=304).contains(&self.dot) {
                self.copiar_vertical();
            }
        }
        if self.scanline < 240 && (1..=256).contains(&self.dot) {
            if self.hit_sprite0_x == Some(self.dot - 1) {
                if !self.sprite0_hit && self.coletar_eventos {
                    self.eventos_apresentacao.push(EventoApresentacao::HitSprite0 {
                        scanline: self.scanline,
                        dot: self.dot,
                    });
                }
                self.sprite0_hit = true;
            }
        }
        fronteira
    }

    fn hash_vram(&self) -> u64 {
        // FNV-1a 64 sobre as nametables físicas + CHR RAM, se houver.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut misturar = |byte: u8| {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for &byte in &self.nametables {
            misturar(byte);
        }
        if self.chr_ram {
            for &byte in &self.chr {
                misturar(byte);
            }
        }
        hash
    }
}

// ---------------------------------------------------------------------------
// APU
// ---------------------------------------------------------------------------

/// Tabela real de length counters (índice = bits 7-3 do registrador de
/// comprimento).
const TABELA_COMPRIMENTO: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96,
    22, 192, 24, 72, 26, 16, 28, 32, 30,
];

/// Um canal da APU (0=pulso 1, 1=pulso 2, 2=triângulo, 3=ruído) no que
/// importa para estado observável: length, envelope/contador linear.
#[derive(Clone, Copy, Default)]
struct CanalApu {
    habilitado: bool,
    comprimento: u8,
    /// Bit de halt do length (e loop do envelope, nos canais com envelope).
    parar_comprimento: bool,
    // Envelope (pulsos e ruído).
    envelope_constante: bool,
    envelope_periodo: u8,
    envelope_iniciar: bool,
    envelope_divisor: u8,
    envelope_nivel: u8,
    // Contador linear (triângulo).
    linear_controle: bool,
    linear_recarga: u8,
    linear_contador: u8,
    linear_recarregar: bool,
}

impl CanalApu {
    fn relogio_quarto(&mut self, eh_triangulo: bool) {
        if eh_triangulo {
            if self.linear_recarregar {
                self.linear_contador = self.linear_recarga;
            } else if self.linear_contador > 0 {
                self.linear_contador -= 1;
            }
            if !self.linear_controle {
                self.linear_recarregar = false;
            }
            return;
        }
        if self.envelope_iniciar {
            self.envelope_iniciar = false;
            self.envelope_nivel = 15;
            self.envelope_divisor = self.envelope_periodo;
        } else if self.envelope_divisor > 0 {
            self.envelope_divisor -= 1;
        } else {
            self.envelope_divisor = self.envelope_periodo;
            if self.envelope_nivel > 0 {
                self.envelope_nivel -= 1;
            } else if self.parar_comprimento {
                // Loop do envelope é o mesmo bit do halt do length.
                self.envelope_nivel = 15;
            }
        }
    }

    fn relogio_meio(&mut self) {
        if self.comprimento > 0 && !self.parar_comprimento {
            self.comprimento -= 1;
        }
    }

    /// Volume corrente do envelope (0 no triângulo, que não tem envelope).
    fn volume_envelope(&self) -> u8 {
        if self.envelope_constante {
            self.envelope_periodo
        } else {
            self.envelope_nivel
        }
    }
}

struct Apu {
    /// Último valor escrito em cada registrador $4000-$4017.
    registradores: [u8; 0x18],
    canais: [CanalApu; 4],
    /// Frame counter: modo 5 passos, IRQ inibido, flag de IRQ e contador
    /// de ciclos de CPU desde o início do ciclo do frame counter.
    frame_cinco_passos: bool,
    frame_irq_inibido: bool,
    frame_irq: bool,
    frame_contador: u32,
    /// DMC apenas armazenado (sem busca de amostras, sem IRQ).
    dmc_habilitado: bool,
}

impl Apu {
    fn novo() -> Apu {
        Apu {
            registradores: [0; 0x18],
            canais: [CanalApu::default(); 4],
            frame_cinco_passos: false,
            frame_irq_inibido: false,
            frame_irq: false,
            frame_contador: 0,
            dmc_habilitado: false,
        }
    }

    fn relogio_quarto(&mut self) {
        for (indice, canal) in self.canais.iter_mut().enumerate() {
            canal.relogio_quarto(indice == 2);
        }
    }

    fn relogio_meio(&mut self) {
        for canal in &mut self.canais {
            canal.relogio_meio();
        }
    }

    /// Um ciclo de CPU do frame counter. Passos (ciclos desde o início):
    /// quarto em 3729, quarto+meio em 7457, quarto em 11186; modo 4:
    /// quarto+meio+IRQ em 14915 e reinicia; modo 5: nada em 14915,
    /// quarto+meio em 18641 e reinicia.
    fn avancar_ciclo(&mut self) {
        self.frame_contador += 1;
        match self.frame_contador {
            3729 | 11186 => self.relogio_quarto(),
            7457 => {
                self.relogio_quarto();
                self.relogio_meio();
            }
            14915 => {
                if self.frame_cinco_passos {
                    // Passo vazio do modo 5.
                } else {
                    self.relogio_quarto();
                    self.relogio_meio();
                    if !self.frame_irq_inibido {
                        self.frame_irq = true;
                    }
                    self.frame_contador = 0;
                }
            }
            18641 => {
                self.relogio_quarto();
                self.relogio_meio();
                self.frame_contador = 0;
            }
            _ => {}
        }
    }

    fn irq_pendente(&self) -> bool {
        self.frame_irq
    }

    /// Escrita em $4000-$4017 (exceto $4014 DMA e $4016 latch, tratados
    /// no barramento).
    fn escrever(&mut self, endereco: u16, valor: u8) {
        self.registradores[(endereco - 0x4000) as usize] = valor;
        match endereco {
            // Registrador de controle de pulso/ruído: duty/volume,
            // halt/loop, volume constante, período do envelope.
            0x4000 | 0x4004 | 0x400c => {
                let canal = match endereco {
                    0x4000 => 0,
                    0x4004 => 1,
                    _ => 3,
                };
                let c = &mut self.canais[canal];
                c.parar_comprimento = valor & 0x20 != 0;
                c.envelope_constante = valor & 0x10 != 0;
                c.envelope_periodo = valor & 0x0f;
            }
            // Sweep dos pulsos: apenas armazenado (já está em
            // `registradores`), sem efeito sobre período.
            0x4001 | 0x4005 => {}
            // Triângulo: controle do contador linear + valor de recarga;
            // o bit de controle é também o halt do length.
            0x4008 => {
                let c = &mut self.canais[2];
                c.linear_controle = valor & 0x80 != 0;
                c.parar_comprimento = valor & 0x80 != 0;
                c.linear_recarga = valor & 0x7f;
            }
            // Registradores de comprimento: carregam length (se canal
            // habilitado), reiniciam envelope/contador linear.
            0x4003 | 0x4007 | 0x400b | 0x400f => {
                let canal = match endereco {
                    0x4003 => 0,
                    0x4007 => 1,
                    0x400b => 2,
                    _ => 3,
                };
                let c = &mut self.canais[canal];
                if c.habilitado {
                    c.comprimento = TABELA_COMPRIMENTO[(valor >> 3) as usize];
                }
                c.envelope_iniciar = true;
                c.linear_recarregar = true;
            }
            // $4015: habilita canais; desabilitar zera o length.
            0x4015 => {
                for (indice, canal) in self.canais.iter_mut().enumerate() {
                    canal.habilitado = valor & (1 << indice) != 0;
                    if !canal.habilitado {
                        canal.comprimento = 0;
                    }
                }
                self.dmc_habilitado = valor & 0x10 != 0;
            }
            // $4017: frame counter.
            0x4017 => {
                self.frame_cinco_passos = valor & 0x80 != 0;
                self.frame_irq_inibido = valor & 0x40 != 0;
                if self.frame_irq_inibido {
                    self.frame_irq = false;
                }
                self.frame_contador = 0;
                if self.frame_cinco_passos {
                    self.relogio_quarto();
                    self.relogio_meio();
                }
            }
            // Períodos, DMC ($4010-$4013) e demais: só armazenados.
            _ => {}
        }
    }

    /// Leitura de $4015: lengths ativos, flag de IRQ do frame counter
    /// (limpa na leitura). Bit 7 (IRQ do DMC) sempre 0.
    fn ler_status(&mut self) -> u8 {
        let mut valor = 0u8;
        for (indice, canal) in self.canais.iter().enumerate() {
            if canal.comprimento > 0 {
                valor |= 1 << indice;
            }
        }
        if self.frame_irq {
            valor |= 0x40;
        }
        self.frame_irq = false;
        valor
    }
}

// ---------------------------------------------------------------------------
// Joypads
// ---------------------------------------------------------------------------

struct Joypads {
    botoes1: u8,
    deslocamento1: u8,
    deslocamento2: u8,
    travado: bool,
}

impl Joypads {
    fn novo() -> Joypads {
        Joypads {
            botoes1: 0,
            deslocamento1: 0,
            deslocamento2: 0,
            travado: false,
        }
    }

    fn escrever_latch(&mut self, valor: u8) {
        self.travado = valor & 1 != 0;
        if self.travado {
            self.deslocamento1 = self.botoes1;
            self.deslocamento2 = 0; // joypad 2 sempre sem botões
        }
    }

    fn ler(&mut self, porta: u8) -> u8 {
        if self.travado {
            // Com o latch alto, lê sempre o botão A corrente.
            self.deslocamento1 = self.botoes1;
            self.deslocamento2 = 0;
        }
        let deslocamento = if porta == 1 {
            &mut self.deslocamento1
        } else {
            &mut self.deslocamento2
        };
        let bit = *deslocamento & 1;
        if !self.travado {
            *deslocamento = (*deslocamento >> 1) | 0x80;
        }
        // Bits altos: open bus típico $40.
        0x40 | bit
    }
}

// ---------------------------------------------------------------------------
// Oráculo: CPU + barramento + relógio
// ---------------------------------------------------------------------------

/// Flags do registrador P.
mod flag {
    pub const CARRY: u8 = 0x01;
    pub const ZERO: u8 = 0x02;
    pub const INTERRUPCAO: u8 = 0x04;
    pub const DECIMAL: u8 = 0x08;
    pub const BREAK: u8 = 0x10;
    pub const SEM_USO: u8 = 0x20;
    pub const OVERFLOW: u8 = 0x40;
    pub const NEGATIVO: u8 = 0x80;
}

/// Estado do mapper (etapa 8). Bancos fisicos mapeados nas janelas
/// da CPU ($8000/$C000, 16 KiB) e da PPU ($0000/$1000, 4 KiB).
///
/// - UxROM (2): escrita em $8000-$FFFF seleciona o banco de $8000
///   (bits baixos, mascara pela quantidade de bancos); ultimo banco
///   fixo em $C000. Conflito de barramento: o valor efetivo e
///   `valor & byte_da_rom_no_endereco`, como na placa UNROM/UOROM.
///   Banco inicial 0 (no hardware e indefinido; deterministico aqui
///   e declarado — jogo correto inicializa antes de usar).
/// - CNROM (3): escrita seleciona o banco CHR de 8 KiB (bits baixos),
///   com o mesmo conflito de barramento. PRG fixa como NROM.
/// - MMC1 (1): registrador serial de 5 bits ($8000-$FFFF, bit7
///   reseta e forca modo PRG fixo-alto); registradores por faixa de
///   endereco: controle $8000 (espelhamento, modo PRG, modo CHR),
///   CHR0 $A000, CHR1 $C000, PRG $E000. Sem conflito de barramento.
///   Reset: controle com bits 2-3 = 11 (fixo-alto), como o hardware.
///   Escrita em ciclos consecutivos (o truque de RMW/inc) nao e
///   modelada: cada escrita conta um bit, como a maioria dos
///   emuladores simples; declarado.
struct Mapper {
    tipo: u16,
    bancos_prg: usize,
    /// Bancos CHR de 4 KiB (0 = CHR RAM de 8 KiB = 2 bancos).
    bancos_chr_4k: usize,
    prg_baixo: usize,
    prg_alto: usize,
    chr_baixo_4k: usize,
    chr_alto_4k: usize,
    // MMC1
    mmc1_deslocamento: u8,
    mmc1_contagem: u8,
    mmc1_controle: u8,
    mmc1_chr0: u8,
    mmc1_chr1: u8,
    mmc1_prg: u8,
}

impl Mapper {
    fn novo(rom: &Rom) -> Mapper {
        let bancos_prg = ines::bancos_prg_16k(rom).max(1);
        let bancos_chr_4k = if rom.chr.is_empty() { 2 } else { rom.chr.len() / 4096 };
        let (prg_baixo, prg_alto) = match rom.cabecalho.mapper {
            2 | 1 => (0, bancos_prg - 1),
            _ if bancos_prg == 1 => (0, 0),
            _ => (0, 1),
        };
        Mapper {
            tipo: rom.cabecalho.mapper,
            bancos_prg,
            bancos_chr_4k,
            prg_baixo,
            prg_alto,
            chr_baixo_4k: 0,
            chr_alto_4k: 1 % bancos_chr_4k.max(1),
            mmc1_deslocamento: 0,
            mmc1_contagem: 0,
            mmc1_controle: 0x0c,
            mmc1_chr0: 0,
            mmc1_chr1: 0,
            mmc1_prg: 0,
        }
    }

    fn aplicar_mmc1(&mut self, ppu: &mut Ppu) {
        // Espelhamento: 0/1 tela unica baixa/alta, 2 vertical, 3 horizontal.
        match self.mmc1_controle & 0x03 {
            0 => ppu.tela_unica = Some(0),
            1 => ppu.tela_unica = Some(1),
            2 => {
                ppu.tela_unica = None;
                ppu.espelhamento = Espelhamento::Vertical;
            }
            _ => {
                ppu.tela_unica = None;
                ppu.espelhamento = Espelhamento::Horizontal;
            }
        }
        // PRG: modo (controle bits 2-3) 0/1 = 32 KiB (bit0 ignorado),
        // 2 = fixo-baixo (banco 0 em $8000), 3 = fixo-alto.
        let mascara = self.bancos_prg - 1;
        let prg = (self.mmc1_prg & 0x0f) as usize & mascara;
        match (self.mmc1_controle >> 2) & 0x03 {
            0 | 1 => {
                self.prg_baixo = prg & !1;
                self.prg_alto = (prg & !1) | 1;
            }
            2 => {
                self.prg_baixo = 0;
                self.prg_alto = prg;
            }
            _ => {
                self.prg_baixo = prg;
                self.prg_alto = self.bancos_prg - 1;
            }
        }
        // CHR: bit4 = 0 -> 8 KiB (CHR0, bit0 ignorado); 1 -> 4+4.
        let mascara_chr = self.bancos_chr_4k - 1;
        if self.mmc1_controle & 0x10 == 0 {
            let base = ((self.mmc1_chr0 & 0x1e) as usize) & mascara_chr;
            self.chr_baixo_4k = base;
            self.chr_alto_4k = (base + 1) & mascara_chr;
        } else {
            self.chr_baixo_4k = (self.mmc1_chr0 as usize) & mascara_chr;
            self.chr_alto_4k = (self.mmc1_chr1 as usize) & mascara_chr;
        }
        self.sincronizar_chr(ppu);
    }

    fn sincronizar_chr(&self, ppu: &mut Ppu) {
        ppu.chr_desloc_baixo = self.chr_baixo_4k * 4096;
        ppu.chr_desloc_alto = self.chr_alto_4k * 4096;
    }

    /// Escrita em $8000-$FFFF. `byte_rom` e o byte da PRG no endereco
    /// (conflito de barramento UxROM/CNROM). Devolve o valor efetivo.
    fn escrever(&mut self, ppu: &mut Ppu, endereco: u16, valor: u8, byte_rom: u8) -> u8 {
        match self.tipo {
            2 => {
                let efetivo = valor & byte_rom;
                self.prg_baixo = (efetivo as usize) & (self.bancos_prg - 1);
                efetivo
            }
            3 => {
                let efetivo = valor & byte_rom;
                let bancos_8k = (self.bancos_chr_4k / 2).max(1);
                let banco = (efetivo as usize) & (bancos_8k - 1);
                self.chr_baixo_4k = banco * 2;
                self.chr_alto_4k = banco * 2 + 1;
                self.sincronizar_chr(ppu);
                efetivo
            }
            1 => {
                if valor & 0x80 != 0 {
                    self.mmc1_deslocamento = 0;
                    self.mmc1_contagem = 0;
                    self.mmc1_controle |= 0x0c;
                    self.aplicar_mmc1(ppu);
                    return valor;
                }
                self.mmc1_deslocamento |= (valor & 1) << self.mmc1_contagem;
                self.mmc1_contagem += 1;
                if self.mmc1_contagem == 5 {
                    let registrador = self.mmc1_deslocamento & 0x1f;
                    self.mmc1_deslocamento = 0;
                    self.mmc1_contagem = 0;
                    match endereco {
                        0x8000..=0x9fff => self.mmc1_controle = registrador,
                        0xa000..=0xbfff => self.mmc1_chr0 = registrador,
                        0xc000..=0xdfff => self.mmc1_chr1 = registrador,
                        _ => self.mmc1_prg = registrador,
                    }
                    self.aplicar_mmc1(ppu);
                }
                valor
            }
            _ => valor,
        }
    }
}

/// O oráculo completo. Além de executar a CPU
/// ([`executar_quadro`](Oraculo::executar_quadro)), expõe o barramento e
/// o relógio para o interpretador da IR executar a própria semântica de
/// CPU sobre o mesmo modelo de dispositivos.
pub struct Oraculo {
    prg: Vec<u8>,
    mapper: Mapper,
    ram: Box<[u8; 2048]>,
    /// RAM de trabalho em $6000-$7FFF (presente em algumas placas NROM;
    /// zerada e gravável).
    prg_ram: Box<[u8; 8192]>,
    ppu: Ppu,
    apu: Apu,
    joypads: Joypads,
    // Registradores da CPU do oráculo.
    pc: u16,
    a: u8,
    x: u8,
    y: u8,
    sp: u8,
    p: u8,
    /// Efeitos acumulados no quadro corrente.
    efeitos: Vec<Efeito>,
    trace: Trace,
    /// Fronteiras de quadro (entrada no scanline 261) já cruzadas.
    quadros_completos: u64,
    /// Referências já fechadas com `fechar_quadro` (número do próximo
    /// quadro).
    quadros_fechados: u64,
    /// Ciclos de CPU já avançados no relógio (paridade do DMA).
    ciclos_cpu_total: u64,
    /// Ciclos de DMA aguardando quem chama somá-los ao avanço.
    dma_pendente: u32,
}

impl Oraculo {
    /// Cria o oráculo para uma ROM do escopo da etapa 8 (mappers
    /// 0/2/3 e MMC1; ver `ines::validar_mapper`). Fora disso, erro
    /// claro. O espelhamento segue o
    /// cabeçalho, exceto quando o perfil resolvido manda outra coisa
    /// (Antarctic Adventure: vertical pela placa KONAMI-NROM-128).
    pub fn novo(rom: &Rom) -> Result<Oraculo, String> {
        Self::novo_com_perfil(rom, &perfil::resolver_automatico(rom))
    }

    /// Oráculo com perfil resolvido explícito: o espelhamento é o do
    /// perfil, o mesmo que o gerador usa — uma decisão só, declarada.
    pub fn novo_com_perfil(rom: &Rom, resolvido: &perfil::Resolvido) -> Result<Oraculo, String> {
        ines::validar_mapper(rom).map_err(|erro| format!("oraculo: {erro}"))?;
        let mut oraculo = Oraculo {
            prg: rom.prg.clone(),
            mapper: Mapper::novo(rom),
            ram: Box::new([0; 2048]),
            prg_ram: Box::new([0; 8192]),
            ppu: Ppu::novo(rom, resolvido.perfil.espelhamento.resolver(rom)),
            apu: Apu::novo(),
            joypads: Joypads::novo(),
            pc: 0,
            a: 0,
            x: 0,
            y: 0,
            sp: 0xfd,
            p: flag::SEM_USO | flag::INTERRUPCAO,
            efeitos: Vec::new(),
            trace: Trace::default(),
            quadros_completos: 0,
            quadros_fechados: 0,
            ciclos_cpu_total: 0,
            dma_pendente: 0,
        };
        oraculo.mapper.sincronizar_chr(&mut oraculo.ppu);
        oraculo.pc = oraculo.vetor(0xfffc);
        // ~7 ciclos do reset: o relógio anda, mas eles não entram no
        // `ciclos_cpu_no_quadro` do quadro 0.
        oraculo.avancar_ciclos(7);
        Ok(oraculo)
    }

    // -- acessores ---------------------------------------------------------

    pub fn ram(&self) -> &[u8; 2048] {
        &self.ram
    }

    pub fn oam(&self) -> &[u8; 256] {
        &self.ppu.oam
    }

    pub fn paleta(&self) -> &[u8; 32] {
        &self.ppu.paleta
    }

    pub fn espelhamento(&self) -> Espelhamento {
        self.ppu.espelhamento
    }

    /// Diagnostico grafico: registradores e memoria da PPU para
    /// renderizar o quadro de referencia fora do oraculo.
    pub fn controle_ppu(&self) -> u8 { self.ppu.controle }
    pub fn mascara_ppu(&self) -> u8 { self.ppu.mascara }
    pub fn nametables(&self) -> &[u8] { &self.ppu.nametables }
    /// CHR inteira (todos os bancos) ou CHR RAM.
    pub fn chr(&self) -> &[u8] { &self.ppu.chr }
    /// CHR visivel de 8 KiB (bancos de 4 KiB mapeados), para renderizar.
    pub fn chr_visivel(&self) -> Vec<u8> {
        let mut visivel = Vec::with_capacity(8192);
        visivel.extend_from_slice(&self.ppu.chr[self.ppu.chr_desloc_baixo..self.ppu.chr_desloc_baixo + 4096]);
        visivel.extend_from_slice(&self.ppu.chr[self.ppu.chr_desloc_alto..self.ppu.chr_desloc_alto + 4096]);
        visivel
    }
    /// Banco fisico de PRG mapeado num endereco da CPU (>= $8000).
    pub fn banco_prg_em(&self, endereco: u16) -> Option<u16> {
        if endereco < 0x8000 {
            None
        } else if endereco < 0xc000 {
            Some(self.mapper.prg_baixo as u16)
        } else {
            Some(self.mapper.prg_alto as u16)
        }
    }
    pub fn bancos_prg(&self) -> (u16, u16) {
        (self.mapper.prg_baixo as u16, self.mapper.prg_alto as u16)
    }
    pub fn bancos_chr_4k(&self) -> (u16, u16) {
        (self.mapper.chr_baixo_4k as u16, self.mapper.chr_alto_4k as u16)
    }
    pub fn mapper_tipo(&self) -> u16 { self.mapper.tipo }
    pub fn loopy_v(&self) -> u16 { self.ppu.v }
    pub fn loopy_t(&self) -> u16 { self.ppu.t }
    pub fn loopy_x(&self) -> u8 { self.ppu.x }

    /// Posição corrente da PPU: (scanline 0..=261, dot 0..=340).
    pub fn posicao_ppu(&self) -> (u16, u16) {
        (self.ppu.scanline, self.ppu.dot)
    }

    /// Liga/desliga o canal lateral de eventos de apresentacao
    /// (etapa 12). Desligado, custo zero e diferencial intacto.
    pub fn ativar_eventos_apresentacao(&mut self, ativar: bool) {
        self.ppu.coletar_eventos = ativar;
        if !ativar {
            self.ppu.eventos_apresentacao.clear();
        }
    }
    pub fn tomar_eventos_apresentacao(&mut self) -> Vec<EventoApresentacao> {
        std::mem::take(&mut self.ppu.eventos_apresentacao)
    }

    pub fn pc(&self) -> u16 {
        self.pc
    }

    pub fn a(&self) -> u8 {
        self.a
    }

    pub fn x(&self) -> u8 {
        self.x
    }

    pub fn y(&self) -> u8 {
        self.y
    }

    pub fn sp(&self) -> u8 {
        self.sp
    }

    pub fn p(&self) -> u8 {
        self.p
    }

    pub fn trace(&self) -> &Trace {
        &self.trace
    }

    /// Length counter corrente de um canal da APU (0..=3).
    pub fn comprimento_canal(&self, canal: usize) -> u8 {
        self.apu.canais[canal].comprimento
    }

    /// Volume corrente do envelope de um canal da APU (0..=3).
    pub fn volume_envelope(&self, canal: usize) -> u8 {
        self.apu.canais[canal].volume_envelope()
    }

    // -- entrada -----------------------------------------------------------

    /// Define os botões do joypad 1 (bits de [`crate::botoes`]). O
    /// joypad 2 é sempre 0.
    pub fn definir_botoes(&mut self, botoes: u8) {
        self.joypads.botoes1 = botoes;
    }

    // -- barramento (para o interpretador da IR) ---------------------------

    /// Lê o barramento da CPU registrando [`Efeito`] quando a leitura
    /// tem efeito colateral observável ($2002/$2004/$2007, $4015,
    /// $4016/$4017).
    pub fn ler_barramento(&mut self, endereco: u16) -> u8 {
        let valor = match endereco {
            0x0000..=0x1fff => self.ram[(endereco & 0x07ff) as usize],
            0x2000..=0x3fff => {
                let registrador = (endereco & 0x07) as u8;
                match self.ppu.ler_registrador(registrador) {
                    Some(valor) => {
                        self.efeitos.push(Efeito::LeituraPpu {
                            registrador,
                            valor,
                        });
                        valor
                    }
                    None => self.ppu.ultimo_barramento,
                }
            }
            0x4015 => {
                let valor = self.apu.ler_status();
                self.efeitos.push(Efeito::LeituraApu { valor });
                valor
            }
            0x4016 | 0x4017 => {
                let porta = if endereco == 0x4016 { 1 } else { 2 };
                let valor = self.joypads.ler(porta);
                self.efeitos.push(Efeito::LerJoypad { porta, valor });
                valor
            }
            0x4000..=0x4014 => self.ppu.ultimo_barramento, // só-escrita: open bus
            0x4018..=0x5fff => 0,                          // expansão: nada
            0x6000..=0x7fff => self.prg_ram[(endereco - 0x6000) as usize],
            _ => self.ler_prg(endereco),
        };
        self.ppu.ultimo_barramento = valor;
        valor
    }

    /// Escreve no barramento da CPU registrando [`Efeito`] quando
    /// aplicável. Escrita em $4014 dispara o DMA de OAM na hora e deixa
    /// os ciclos em [`ciclos_dma_pendentes`](Oraculo::ciclos_dma_pendentes).
    pub fn escrever_barramento(&mut self, endereco: u16, valor: u8) {
        self.ppu.ultimo_barramento = valor;
        match endereco {
            0x0000..=0x1fff => self.ram[(endereco & 0x07ff) as usize] = valor,
            0x2000..=0x3fff => {
                let registrador = (endereco & 0x07) as u8;
                self.efeitos.push(Efeito::EscritaPpu {
                    registrador,
                    valor,
                });
                self.ppu.escrever_registrador(registrador, valor);
            }
            0x4014 => {
                self.efeitos.push(Efeito::TransferirOam { pagina: valor });
                let base = (valor as u16) << 8;
                for i in 0..256u16 {
                    let byte = self.ler_sem_efeito(base + i);
                    let destino = self.ppu.oam_endereco.wrapping_add(i as u8);
                    self.ppu.oam[destino as usize] = byte;
                }
                // 513 ciclos se o DMA começa em ciclo par, 514 se ímpar.
                self.dma_pendente += if self.ciclos_cpu_total % 2 == 0 {
                    513
                } else {
                    514
                };
            }
            0x4016 => {
                self.efeitos.push(Efeito::EscritaJoypad { valor });
                self.joypads.escrever_latch(valor);
            }
            0x4000..=0x4017 => {
                self.efeitos.push(Efeito::EscritaApu {
                    registrador: endereco,
                    valor,
                });
                self.apu.escrever(endereco, valor);
            }
            0x4018..=0x5fff => {}
            0x6000..=0x7fff => self.prg_ram[(endereco - 0x6000) as usize] = valor,
            _ => {
                // $8000-$FFFF: registrador de mapper (1/2/3) ou nada (0).
                if self.mapper.tipo != 0 {
                    let byte_rom = self.ler_prg(endereco);
                    // Empréstimo dividido: mapper e ppu são campos
                    // distintos, mas o borrow checker precisa ver.
                    let efetivo = {
                        let mapper = &mut self.mapper;
                        let ppu = &mut self.ppu;
                        mapper.escrever(ppu, endereco, valor, byte_rom)
                    };
                    self.efeitos.push(Efeito::EscritaMapper {
                        endereco,
                        valor: efetivo,
                    });
                    if self.ppu.coletar_eventos {
                        let (baixo, alto) = self.bancos_chr_4k();
                        self.ppu.eventos_apresentacao.push(
                            EventoApresentacao::TrocaBancoChr {
                                baixo_4k: baixo,
                                alto_4k: alto,
                                scanline: self.ppu.scanline,
                            },
                        );
                    }
                }
            }
        }
    }

    fn ler_prg(&self, endereco: u16) -> u8 {
        let banco = if endereco < 0xc000 {
            self.mapper.prg_baixo
        } else {
            self.mapper.prg_alto
        };
        self.prg[banco * 16 * 1024 + (endereco as usize & 0x3fff)]
    }

    /// Leitura sem efeito colateral nem registro (busca de opcode, fonte
    /// do DMA, vetores). Registradores de dispositivo devolvem open bus
    /// ou 0 conforme o endereço, sem tocar estado.
    fn ler_sem_efeito(&self, endereco: u16) -> u8 {
        match endereco {
            0x0000..=0x1fff => self.ram[(endereco & 0x07ff) as usize],
            0x2000..=0x4017 => self.ppu.ultimo_barramento,
            0x4018..=0x5fff => 0,
            0x6000..=0x7fff => self.prg_ram[(endereco - 0x6000) as usize],
            _ => self.ler_prg(endereco),
        }
    }

    /// Lê um u16 little-endian do barramento sem efeito colateral (para
    /// os vetores $FFFA/$FFFC/$FFFE).
    pub fn vetor(&self, endereco: u16) -> u16 {
        let baixo = self.ler_sem_efeito(endereco) as u16;
        let alto = self.ler_sem_efeito(endereco.wrapping_add(1)) as u16;
        baixo | (alto << 8)
    }

    /// Ciclos de DMA de OAM acumulados desde a última chamada. Quem
    /// executa (CPU do oráculo ou interpretador da IR) soma esses ciclos
    /// ao avanço de relógio da instrução que escreveu em $4014.
    pub fn ciclos_dma_pendentes(&mut self) -> u32 {
        let ciclos = self.dma_pendente;
        self.dma_pendente = 0;
        ciclos
    }

    // -- relógio e interrupções --------------------------------------------

    /// Avança o relógio: PPU a 3 dots por ciclo de CPU, APU a 1 ciclo
    /// por ciclo. Cruzar a entrada do scanline 261 completa um quadro.
    ///
    /// Contrato de fase para quem executa instruções sobre este
    /// barramento (interpretador da IR): avançar `ciclos_base` antes
    /// dos efeitos da instrução e o restante (extras + DMA) depois,
    /// como a CPU do oráculo faz. Sem isso, o polling
    /// `LDA $2002 / BPL` com NMI ligado trava (ver doc do módulo).
    pub fn avancar_ciclos(&mut self, ciclos: u32) {
        for _ in 0..ciclos {
            self.ciclos_cpu_total += 1;
            self.apu.avancar_ciclo();
            for _ in 0..3 {
                if self.ppu.avancar_dot() {
                    self.quadros_completos += 1;
                }
            }
        }
    }

    /// Consome um NMI pendente (borda de vblank com NMI habilitado, ou
    /// habilitação durante o vblank). Devolve `true` se havia um.
    pub fn tomar_nmi(&mut self) -> bool {
        let pendente = self.ppu.nmi_pendente;
        self.ppu.nmi_pendente = false;
        pendente
    }

    /// IRQ pendente (frame counter da APU; DMC não gera). Quem chama
    /// decide pelo flag I.
    pub fn irq_pendente(&self) -> bool {
        self.apu.irq_pendente()
    }

    /// Fronteiras de quadro já cruzadas pelo relógio da PPU.
    pub fn quadros_completos(&self) -> u64 {
        self.quadros_completos
    }

    // -- fechamento de quadro ----------------------------------------------

    /// Monta a referência do quadro corrente com os registradores dados
    /// (os da CPU que executou — oráculo ou IR) e limpa os efeitos
    /// acumulados. `ciclos` é o total de ciclos de CPU gastos no quadro.
    pub fn fechar_quadro(
        &mut self,
        pc: u16,
        a: u8,
        x: u8,
        y: u8,
        sp: u8,
        p: u8,
        ciclos: u64,
    ) -> QuadroReferencia {
        let efeitos = std::mem::take(&mut self.efeitos);
        let escritas_apu = efeitos
            .iter()
            .filter_map(|efeito| match efeito {
                Efeito::EscritaApu {
                    registrador,
                    valor,
                } => Some((*registrador, *valor)),
                _ => None,
            })
            .collect();
        let numero = self.quadros_fechados;
        self.quadros_fechados += 1;
        self.trace.total_quadros = self.quadros_fechados;
        QuadroReferencia {
            numero,
            ram: self.ram.clone(),
            oam: self.ppu.oam.clone(),
            paleta: self.ppu.paleta,
            hash_vram: self.ppu.hash_vram(),
            efeitos,
            escritas_apu,
            pc,
            a,
            x,
            y,
            sp,
            p,
            ciclos_cpu_no_quadro: ciclos,
            bancos_prg: self.bancos_prg(),
            bancos_chr_4k: self.bancos_chr_4k(),
        }
    }

    /// Executa a CPU do oráculo até completar um quadro da PPU e devolve
    /// a referência dele.
    pub fn executar_quadro(&mut self) -> QuadroReferencia {
        let alvo = self.quadros_completos + 1;
        let mut ciclos: u64 = 0;
        while self.quadros_completos < alvo {
            if self.tomar_nmi() {
                ciclos += self.atender_interrupcao(0xfffa);
            } else if self.irq_pendente() && self.p & flag::INTERRUPCAO == 0 {
                ciclos += self.atender_interrupcao(0xfffe);
            } else {
                ciclos += self.executar_instrucao();
            }
        }
        self.fechar_quadro(self.pc, self.a, self.x, self.y, self.sp, self.p, ciclos)
    }

    /// Executa `quantidade` quadros; `roteiro` recebe o número absoluto
    /// do quadro (0-based) e devolve os botões do joypad 1 dele.
    pub fn executar_quadros(
        &mut self,
        quantidade: u64,
        roteiro: impl Fn(u64) -> u8,
    ) -> Vec<QuadroReferencia> {
        let mut quadros = Vec::with_capacity(quantidade as usize);
        for _ in 0..quantidade {
            self.definir_botoes(roteiro(self.quadros_fechados));
            quadros.push(self.executar_quadro());
        }
        quadros
    }
}

// ---------------------------------------------------------------------------
// CPU 6502 oficial
// ---------------------------------------------------------------------------

impl Oraculo {
    fn definir_flag(&mut self, mascara: u8, ligado: bool) {
        if ligado {
            self.p |= mascara;
        } else {
            self.p &= !mascara;
        }
        self.p = (self.p & !flag::BREAK) | flag::SEM_USO;
    }

    fn definir_nz(&mut self, valor: u8) {
        self.definir_flag(flag::ZERO, valor == 0);
        self.definir_flag(flag::NEGATIVO, valor & 0x80 != 0);
    }

    fn empurrar(&mut self, valor: u8) {
        self.escrever_barramento(0x0100 | self.sp as u16, valor);
        self.sp = self.sp.wrapping_sub(1);
    }

    fn puxar(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        self.ler_barramento(0x0100 | self.sp as u16)
    }

    fn empurrar_u16(&mut self, valor: u16) {
        self.empurrar((valor >> 8) as u8);
        self.empurrar(valor as u8);
    }

    fn puxar_u16(&mut self) -> u16 {
        let baixo = self.puxar() as u16;
        let alto = self.puxar() as u16;
        baixo | (alto << 8)
    }

    /// Sequência de interrupção (NMI/IRQ): empurra PC e P (B=0), I=1,
    /// PC=vetor, 7 ciclos.
    fn atender_interrupcao(&mut self, vetor: u16) -> u64 {
        self.empurrar_u16(self.pc);
        let p = (self.p & !flag::BREAK) | flag::SEM_USO;
        self.empurrar(p);
        self.definir_flag(flag::INTERRUPCAO, true);
        self.pc = self.vetor(vetor);
        self.avancar_ciclos(7);
        7
    }

    /// Resolve o endereço efetivo dos modos com memória. Devolve
    /// (endereço, cruzou_página). Para JMP indireto aplica o bug de
    /// página do hardware.
    fn endereco_efetivo(&mut self, instrucao: &Instrucao) -> (u16, bool) {
        let operando = instrucao.operando;
        match instrucao.modo {
            ModoEndereco::PaginaZero => (operando, false),
            ModoEndereco::PaginaZeroX => ((operando as u8).wrapping_add(self.x) as u16, false),
            ModoEndereco::PaginaZeroY => ((operando as u8).wrapping_add(self.y) as u16, false),
            ModoEndereco::Absoluto => (operando, false),
            ModoEndereco::AbsolutoX => {
                let efetivo = operando.wrapping_add(self.x as u16);
                (efetivo, operando & 0xff00 != efetivo & 0xff00)
            }
            ModoEndereco::AbsolutoY => {
                let efetivo = operando.wrapping_add(self.y as u16);
                (efetivo, operando & 0xff00 != efetivo & 0xff00)
            }
            ModoEndereco::IndiretoX => {
                let ponteiro = (operando as u8).wrapping_add(self.x);
                let baixo = self.ler_barramento(ponteiro as u16) as u16;
                let alto = self.ler_barramento(ponteiro.wrapping_add(1) as u16) as u16;
                (baixo | (alto << 8), false)
            }
            ModoEndereco::IndiretoY => {
                let ponteiro = operando as u8;
                let baixo = self.ler_barramento(ponteiro as u16) as u16;
                let alto = self.ler_barramento(ponteiro.wrapping_add(1) as u16) as u16;
                let base = baixo | (alto << 8);
                let efetivo = base.wrapping_add(self.y as u16);
                (efetivo, base & 0xff00 != efetivo & 0xff00)
            }
            ModoEndereco::Indireto => {
                // Bug do 6502: o byte alto vem da mesma página do
                // ponteiro, sem carregar para a página seguinte.
                let baixo = self.ler_barramento(operando) as u16;
                let endereco_alto = (operando & 0xff00) | (operando.wrapping_add(1) & 0x00ff);
                let alto = self.ler_barramento(endereco_alto) as u16;
                (baixo | (alto << 8), false)
            }
            _ => (operando, false),
        }
    }

    fn comparar(&mut self, registrador: u8, valor: u8) {
        let diferenca = registrador.wrapping_sub(valor);
        self.definir_flag(flag::CARRY, registrador >= valor);
        self.definir_nz(diferenca);
    }

    /// ADC com o operando já preparado (SBC chama com o complemento):
    /// sem modo decimal, como no 2A03.
    fn somar_com_carry(&mut self, valor: u8, original: u8) {
        let carry = (self.p & flag::CARRY) as u16;
        let soma = self.a as u16 + valor as u16 + carry;
        let resultado = soma as u8;
        self.definir_flag(flag::CARRY, soma > 0xff);
        // Overflow: sinais dos operandos iguais, resultado diferente.
        // Para SBC, `original` é o operando sem complemento e a fórmula
        // clássica (a^original)&(a^resultado) vale; para ADC original=valor.
        let overflow = if valor == original {
            !(self.a ^ valor) & (self.a ^ resultado) & 0x80 != 0
        } else {
            (self.a ^ original) & (self.a ^ resultado) & 0x80 != 0
        };
        self.definir_flag(flag::OVERFLOW, overflow);
        self.a = resultado;
        self.definir_nz(resultado);
    }

    fn deslocar(&mut self, mnemonico: Mnemonico, valor: u8) -> u8 {
        let carry_antes = self.p & flag::CARRY != 0;
        let (resultado, carry) = match mnemonico {
            Mnemonico::Asl => (valor << 1, valor & 0x80 != 0),
            Mnemonico::Lsr => (valor >> 1, valor & 0x01 != 0),
            Mnemonico::Rol => ((valor << 1) | carry_antes as u8, valor & 0x80 != 0),
            Mnemonico::Ror => ((valor >> 1) | ((carry_antes as u8) << 7), valor & 0x01 != 0),
            _ => unreachable!(),
        };
        self.definir_flag(flag::CARRY, carry);
        self.definir_nz(resultado);
        resultado
    }

    /// Executa uma instrução da CPU do oráculo, avança o relógio pelos
    /// ciclos dela (incluindo DMA pendente) e devolve o total.
    fn executar_instrucao(&mut self) -> u64 {
        let endereco_instrucao = self.pc;
        let bytes = [
            self.ler_sem_efeito(self.pc),
            self.ler_sem_efeito(self.pc.wrapping_add(1)),
            self.ler_sem_efeito(self.pc.wrapping_add(2)),
        ];
        let instrucao = match decodificar(&bytes) {
            Ok(instrucao) => instrucao,
            Err(_) => panic!(
                "oraculo: opcode ilegal 0x{:02x} executado em 0x{:04x} \
                 (execucao em dado?)",
                bytes[0], endereco_instrucao
            ),
        };
        self.trace.executados.insert(endereco_instrucao);
        *self.trace.contagem.entry(endereco_instrucao).or_insert(0) += 1;
        if let Some(banco) = self.banco_prg_em(endereco_instrucao) {
            let canonico = if self.prg.len() == 16 * 1024 && matches!(self.mapper.tipo, 0 | 3) {
                endereco_instrucao | 0x4000
            } else {
                endereco_instrucao
            };
            self.trace.executados_banco.insert((banco, canonico));
            *self.trace.contagem_banco.entry((banco, canonico)).or_insert(0) += 1;
        }
        self.trace.total_instrucoes += 1;

        let seguinte = self.pc.wrapping_add(instrucao.tamanho as u16);
        let mut ciclos = instrucao.ciclos as u64;
        let mnemonico = instrucao.mnemonico;
        // Ordem de fase: relógio anda ciclos_base, os efeitos no
        // barramento acontecem, e extras/DMA andam no fim (ver doc do
        // módulo; é o que destrava o polling de vblank do Antarctic).
        let adiantados = ciclos;
        self.avancar_ciclos(adiantados as u32);

        match mnemonico {
            // -- desvios condicionais --
            Mnemonico::Bcc
            | Mnemonico::Bcs
            | Mnemonico::Beq
            | Mnemonico::Bmi
            | Mnemonico::Bne
            | Mnemonico::Bpl
            | Mnemonico::Bvc
            | Mnemonico::Bvs => {
                let condicao = match mnemonico {
                    Mnemonico::Bcc => self.p & flag::CARRY == 0,
                    Mnemonico::Bcs => self.p & flag::CARRY != 0,
                    Mnemonico::Beq => self.p & flag::ZERO != 0,
                    Mnemonico::Bmi => self.p & flag::NEGATIVO != 0,
                    Mnemonico::Bne => self.p & flag::ZERO == 0,
                    Mnemonico::Bpl => self.p & flag::NEGATIVO == 0,
                    Mnemonico::Bvc => self.p & flag::OVERFLOW == 0,
                    _ => self.p & flag::OVERFLOW != 0,
                };
                if condicao {
                    let destino = seguinte
                        .wrapping_add(instrucao.operando as u8 as i8 as i16 as u16);
                    ciclos += 1;
                    if seguinte & 0xff00 != destino & 0xff00 {
                        ciclos += 1;
                    }
                    self.pc = destino;
                } else {
                    self.pc = seguinte;
                }
            }
            // -- saltos e sub-rotinas --
            Mnemonico::Jmp => {
                let (alvo, _) = self.endereco_efetivo(&instrucao);
                if instrucao.modo == ModoEndereco::Indireto {
                    self.trace
                        .saltos_indiretos
                        .entry(endereco_instrucao)
                        .or_default()
                        .insert(alvo);
                    if let Some(banco) = self.banco_prg_em(endereco_instrucao) {
                        let canonico = if self.prg.len() == 16 * 1024
                            && matches!(self.mapper.tipo, 0 | 3)
                        {
                            endereco_instrucao | 0x4000
                        } else {
                            endereco_instrucao
                        };
                        self.trace
                            .saltos_indiretos_banco
                            .entry((banco, canonico))
                            .or_default()
                            .insert(alvo);
                    }
                }
                self.pc = alvo;
            }
            Mnemonico::Jsr => {
                self.empurrar_u16(seguinte.wrapping_sub(1));
                self.pc = instrucao.operando;
            }
            Mnemonico::Rts => {
                self.pc = self.puxar_u16().wrapping_add(1);
            }
            Mnemonico::Rti => {
                let p = self.puxar();
                self.p = (p & !flag::BREAK) | flag::SEM_USO;
                self.pc = self.puxar_u16();
            }
            Mnemonico::Brk => {
                self.empurrar_u16(seguinte.wrapping_add(1));
                let p = self.p | flag::BREAK | flag::SEM_USO;
                self.empurrar(p);
                self.definir_flag(flag::INTERRUPCAO, true);
                self.pc = self.vetor(0xfffe);
            }
            // -- pilha --
            Mnemonico::Pha => {
                self.empurrar(self.a);
                self.pc = seguinte;
            }
            Mnemonico::Php => {
                let p = self.p | flag::BREAK | flag::SEM_USO;
                self.empurrar(p);
                self.pc = seguinte;
            }
            Mnemonico::Pla => {
                self.a = self.puxar();
                self.definir_nz(self.a);
                self.pc = seguinte;
            }
            Mnemonico::Plp => {
                let p = self.puxar();
                self.p = (p & !flag::BREAK) | flag::SEM_USO;
                self.pc = seguinte;
            }
            // -- transferências e incrementos de registrador --
            Mnemonico::Tax => {
                self.x = self.a;
                self.definir_nz(self.x);
                self.pc = seguinte;
            }
            Mnemonico::Tay => {
                self.y = self.a;
                self.definir_nz(self.y);
                self.pc = seguinte;
            }
            Mnemonico::Txa => {
                self.a = self.x;
                self.definir_nz(self.a);
                self.pc = seguinte;
            }
            Mnemonico::Tya => {
                self.a = self.y;
                self.definir_nz(self.a);
                self.pc = seguinte;
            }
            Mnemonico::Tsx => {
                self.x = self.sp;
                self.definir_nz(self.x);
                self.pc = seguinte;
            }
            Mnemonico::Txs => {
                self.sp = self.x;
                self.pc = seguinte;
            }
            Mnemonico::Inx => {
                self.x = self.x.wrapping_add(1);
                self.definir_nz(self.x);
                self.pc = seguinte;
            }
            Mnemonico::Iny => {
                self.y = self.y.wrapping_add(1);
                self.definir_nz(self.y);
                self.pc = seguinte;
            }
            Mnemonico::Dex => {
                self.x = self.x.wrapping_sub(1);
                self.definir_nz(self.x);
                self.pc = seguinte;
            }
            Mnemonico::Dey => {
                self.y = self.y.wrapping_sub(1);
                self.definir_nz(self.y);
                self.pc = seguinte;
            }
            // -- flags --
            Mnemonico::Clc => {
                self.definir_flag(flag::CARRY, false);
                self.pc = seguinte;
            }
            Mnemonico::Sec => {
                self.definir_flag(flag::CARRY, true);
                self.pc = seguinte;
            }
            Mnemonico::Cli => {
                self.definir_flag(flag::INTERRUPCAO, false);
                self.pc = seguinte;
            }
            Mnemonico::Sei => {
                self.definir_flag(flag::INTERRUPCAO, true);
                self.pc = seguinte;
            }
            Mnemonico::Cld => {
                self.definir_flag(flag::DECIMAL, false);
                self.pc = seguinte;
            }
            Mnemonico::Sed => {
                // O flag existe, mas ADC/SBC do 2A03 ignoram decimal.
                self.definir_flag(flag::DECIMAL, true);
                self.pc = seguinte;
            }
            Mnemonico::Clv => {
                self.definir_flag(flag::OVERFLOW, false);
                self.pc = seguinte;
            }
            Mnemonico::Nop => {
                self.pc = seguinte;
            }
            // -- armazenamentos --
            Mnemonico::Sta | Mnemonico::Stx | Mnemonico::Sty => {
                let (endereco, _) = self.endereco_efetivo(&instrucao);
                let valor = match mnemonico {
                    Mnemonico::Sta => self.a,
                    Mnemonico::Stx => self.x,
                    _ => self.y,
                };
                self.escrever_barramento(endereco, valor);
                self.pc = seguinte;
            }
            // -- deslocamentos --
            Mnemonico::Asl | Mnemonico::Lsr | Mnemonico::Rol | Mnemonico::Ror => {
                if instrucao.modo == ModoEndereco::Acumulador {
                    self.a = self.deslocar(mnemonico, self.a);
                } else {
                    let (endereco, _) = self.endereco_efetivo(&instrucao);
                    let valor = self.ler_barramento(endereco);
                    let resultado = self.deslocar(mnemonico, valor);
                    self.escrever_barramento(endereco, resultado);
                }
                self.pc = seguinte;
            }
            // -- incremento/decremento de memória --
            Mnemonico::Inc | Mnemonico::Dec => {
                let (endereco, _) = self.endereco_efetivo(&instrucao);
                let valor = self.ler_barramento(endereco);
                let resultado = if mnemonico == Mnemonico::Inc {
                    valor.wrapping_add(1)
                } else {
                    valor.wrapping_sub(1)
                };
                self.definir_nz(resultado);
                self.escrever_barramento(endereco, resultado);
                self.pc = seguinte;
            }
            // -- leitura e ALU --
            _ => {
                // Ciclo extra de página: precisa do endereço antes da
                // leitura; resolve aqui e lê direto.
                let valor = if instrucao.modo == ModoEndereco::Imediato {
                    instrucao.operando as u8
                } else {
                    let (endereco, cruzou) = self.endereco_efetivo(&instrucao);
                    if cruzou && instrucao.ciclo_extra_pagina {
                        ciclos += 1;
                    }
                    self.ler_barramento(endereco)
                };
                match mnemonico {
                    Mnemonico::Lda => {
                        self.a = valor;
                        self.definir_nz(valor);
                    }
                    Mnemonico::Ldx => {
                        self.x = valor;
                        self.definir_nz(valor);
                    }
                    Mnemonico::Ldy => {
                        self.y = valor;
                        self.definir_nz(valor);
                    }
                    Mnemonico::Adc => self.somar_com_carry(valor, valor),
                    Mnemonico::Sbc => self.somar_com_carry(!valor, valor),
                    Mnemonico::And => {
                        self.a &= valor;
                        self.definir_nz(self.a);
                    }
                    Mnemonico::Ora => {
                        self.a |= valor;
                        self.definir_nz(self.a);
                    }
                    Mnemonico::Eor => {
                        self.a ^= valor;
                        self.definir_nz(self.a);
                    }
                    Mnemonico::Cmp => self.comparar(self.a, valor),
                    Mnemonico::Cpx => self.comparar(self.x, valor),
                    Mnemonico::Cpy => self.comparar(self.y, valor),
                    Mnemonico::Bit => {
                        self.definir_flag(flag::ZERO, self.a & valor == 0);
                        self.definir_flag(flag::NEGATIVO, valor & 0x80 != 0);
                        self.definir_flag(flag::OVERFLOW, valor & 0x40 != 0);
                    }
                    _ => unreachable!("mnemonico nao tratado: {:?}", mnemonico),
                }
                self.pc = seguinte;
            }
        }
        ciclos += self.ciclos_dma_pendentes() as u64;
        self.avancar_ciclos((ciclos - adiantados) as u32);
        ciclos
    }
}

// ---------------------------------------------------------------------------
// Testes com ROMs sintéticas
// ---------------------------------------------------------------------------

#[cfg(test)]
mod testes {
    use super::*;
    use std::cell::RefCell;

    /// Monta uma ROM iNES NROM 16 KiB: programa em $C000, handler de NMI
    /// em $C200, handler de IRQ em $C210, vetores apontando para eles.
    fn montar_rom_com(
        programa: &[u8],
        nmi: &[u8],
        irq: &[u8],
        espelhamento: Espelhamento,
        chr_rom: bool,
    ) -> Rom {
        let mut bytes = vec![0u8; 16 + 16 * 1024 + if chr_rom { 8 * 1024 } else { 0 }];
        bytes[0..4].copy_from_slice(b"NES\x1a");
        bytes[4] = 1; // 16 KiB de PRG
        bytes[5] = if chr_rom { 1 } else { 0 };
        bytes[6] = match espelhamento {
            Espelhamento::Horizontal => 0x00,
            Espelhamento::Vertical => 0x01,
            Espelhamento::QuatroTelas => 0x08,
        };
        let prg = &mut bytes[16..16 + 16 * 1024];
        prg[..programa.len()].copy_from_slice(programa);
        prg[0x200..0x200 + nmi.len()].copy_from_slice(nmi);
        prg[0x210..0x210 + irq.len()].copy_from_slice(irq);
        // Vetores no fim da PRG (espelhada em $C000-$FFFF).
        prg[0x3ffa..0x3ffc].copy_from_slice(&0xc200u16.to_le_bytes()); // NMI
        prg[0x3ffc..0x3ffe].copy_from_slice(&0xc000u16.to_le_bytes()); // reset
        prg[0x3ffe..0x4000].copy_from_slice(&0xc210u16.to_le_bytes()); // IRQ
        ines::analisar(&bytes).unwrap()
    }

    fn montar_rom(programa: &[u8]) -> Rom {
        montar_rom_com(
            programa,
            &[0x40], // RTI
            &[0x40], // RTI
            Espelhamento::Horizontal,
            true,
        )
    }

    /// Acrescenta `JMP $` (loop infinito) ao fim do programa.
    fn com_loop(mut programa: Vec<u8>) -> Vec<u8> {
        let endereco = 0xc000 + programa.len() as u16;
        programa.extend_from_slice(&[0x4c, endereco as u8, (endereco >> 8) as u8]);
        programa
    }

    fn oraculo_de(programa: Vec<u8>) -> Oraculo {
        Oraculo::novo(&montar_rom(&com_loop(programa))).unwrap()
    }

    fn escrever_vram(oraculo: &mut Oraculo, endereco: u16, valor: u8) {
        oraculo.escrever_barramento(0x2006, (endereco >> 8) as u8);
        oraculo.escrever_barramento(0x2006, endereco as u8);
        oraculo.escrever_barramento(0x2007, valor);
    }

    fn ler_vram(oraculo: &mut Oraculo, endereco: u16) -> u8 {
        oraculo.escrever_barramento(0x2006, (endereco >> 8) as u8);
        oraculo.escrever_barramento(0x2006, endereco as u8);
        if endereco >= 0x3f00 {
            oraculo.ler_barramento(0x2007) // paleta: imediato
        } else {
            let _ = oraculo.ler_barramento(0x2007); // buffer atrasado
            oraculo.ler_barramento(0x2007)
        }
    }

    #[test]
    fn adc_sbc_flags() {
        let mut oraculo = oraculo_de(vec![
            0x18, // CLC
            0xa9, 0x50, // LDA #$50
            0x69, 0x50, // ADC #$50 -> $A0, V=1, N=1, C=0
            0x85, 0x00, // STA $00
            0x08, // PHP
            0x68, // PLA
            0x85, 0x01, // STA $01
            0x38, // SEC
            0xa9, 0x00, // LDA #$00
            0xe9, 0x01, // SBC #$01 -> $FF, C=0, N=1, V=0
            0x85, 0x02, // STA $02
            0x08, 0x68, 0x85, 0x03, // PHP; PLA; STA $03
            0xa9, 0x7f, // LDA #$7F
            0x18, // CLC
            0x69, 0x01, // ADC #$01 -> $80, V=1
            0x85, 0x04, // STA $04
            0xa9, 0xff, // LDA #$FF
            0x38, // SEC
            0x69, 0x00, // ADC #$00 -> $00, C=1, Z=1
            0x85, 0x05, // STA $05
            0x08, 0x68, 0x85, 0x06, // PHP; PLA; STA $06
        ]);
        let quadro = oraculo.executar_quadro();
        assert_eq!(quadro.ram[0], 0xa0);
        assert_eq!(quadro.ram[1], 0xf4); // N|V|U|B|I
        assert_eq!(quadro.ram[2], 0xff);
        assert_eq!(quadro.ram[3], 0xb4); // N|U|B|I
        assert_eq!(quadro.ram[4], 0x80);
        assert_eq!(quadro.ram[5], 0x00);
        assert_eq!(quadro.ram[6], 0x37); // U|B|I|Z|C
    }

    #[test]
    fn bit_shifts_e_comparacoes() {
        let mut oraculo = oraculo_de(vec![
            0xa9, 0xc0, // LDA #$C0
            0x85, 0x10, // STA $10
            0xa9, 0x0f, // LDA #$0F
            0x24, 0x10, // BIT $10 -> N=1, V=1, Z=1 ($0F & $C0 = 0)
            0x08, 0x68, 0x85, 0x00, // PHP; PLA; STA $00
            0xa9, 0x81, // LDA #$81
            0x0a, // ASL A -> $02, C=1
            0x85, 0x01, // STA $01
            0x2a, // ROL A -> $05, C=0
            0x85, 0x02, // STA $02
            0x4a, // LSR A -> $02, C=1
            0x6a, // ROR A -> $81, C=0
            0x85, 0x03, // STA $03
            0xc9, 0x81, // CMP #$81 -> Z=1, C=1
            0x08, 0x68, 0x85, 0x04, // PHP; PLA; STA $04
        ]);
        let quadro = oraculo.executar_quadro();
        assert_eq!(quadro.ram[0], 0xf6); // N|V|U|B|I|Z
        assert_eq!(quadro.ram[1], 0x02);
        assert_eq!(quadro.ram[2], 0x05);
        assert_eq!(quadro.ram[3], 0x81);
        assert_eq!(quadro.ram[4], 0x77); // V|U|B|I|Z|C (V veio do BIT)
    }

    #[test]
    fn desvio_condicional_e_ciclo_de_pagina() {
        // BEQ tomado pula o LDA #$FF.
        let mut oraculo = oraculo_de(vec![
            0xa9, 0x00, // LDA #$00
            0xf0, 0x02, // BEQ +2
            0xa9, 0xff, // LDA #$FF (pulado)
            0x85, 0x00, // STA $00
        ]);
        let quadro = oraculo.executar_quadro();
        assert_eq!(quadro.ram[0], 0x00);

        // Ciclos: LDA absoluto,X cruzando pagina custa +1; sem cruzar, nao.
        let mut oraculo = oraculo_de(vec![
            0xa2, 0x01, // LDX #$01
            0xbd, 0xff, 0xc0, // LDA $C0FF,X -> $C100 (cruza)
            0xbd, 0xfe, 0xc0, // LDA $C0FE,X -> $C0FF (nao cruza)
        ]);
        assert_eq!(oraculo.executar_instrucao(), 2); // LDX
        assert_eq!(oraculo.executar_instrucao(), 5); // LDA cruzando
        assert_eq!(oraculo.executar_instrucao(), 4); // LDA sem cruzar

        // Desvio tomado cruzando pagina: 2+1+1 ciclos.
        let mut programa = vec![0xea; 0xf0];
        programa.extend_from_slice(&[0xf0, 0x20]); // BEQ em $C0F0 -> $C112
        let mut oraculo = Oraculo::novo(&montar_rom(&programa)).unwrap();
        oraculo.pc = 0xc0f0;
        oraculo.p |= flag::ZERO;
        assert_eq!(oraculo.executar_instrucao(), 4);
        assert_eq!(oraculo.pc(), 0xc112);
        // Desvio nao tomado: 2 ciclos.
        oraculo.pc = 0xc0f0;
        oraculo.p &= !flag::ZERO;
        assert_eq!(oraculo.executar_instrucao(), 2);
        assert_eq!(oraculo.pc(), 0xc0f2);
    }

    #[test]
    fn pilha_jsr_rts() {
        // JSR $C00A; STA $00; loop; (preenchimento); sub: LDA #$42; PHA;
        // LDA #$00; PLA; RTS
        let mut programa = vec![
            0x20, 0x0a, 0xc0, // JSR $C00A
            0x85, 0x00, // STA $00
        ];
        programa = com_loop(programa); // loop em $C005..$C007
        programa.resize(0x0a, 0xea);
        programa.extend_from_slice(&[
            0xa9, 0x42, // LDA #$42
            0x48, // PHA
            0xa9, 0x00, // LDA #$00
            0x68, // PLA
            0x60, // RTS
        ]);
        let mut oraculo = Oraculo::novo(&montar_rom(&programa)).unwrap();
        let quadro = oraculo.executar_quadro();
        assert_eq!(quadro.ram[0], 0x42);
        assert_eq!(quadro.sp, 0xfd); // pilha equilibrada
        assert!(oraculo.trace().executados.contains(&0xc00a));
    }

    #[test]
    fn jmp_indireto_com_bug_de_pagina() {
        let mut programa = vec![0x6c, 0xff, 0x02]; // JMP ($02FF)
        programa.resize(0x100, 0xea);
        programa.extend_from_slice(&[0xa9, 0x77, 0x85, 0x00]); // $C100: LDA #$77; STA $00
        programa = com_loop(programa);
        programa.resize(0x200, 0xea);
        // $C200 seria o handler de NMI no helper; usa outro destino errado.
        let mut oraculo = Oraculo::novo(&montar_rom(&programa)).unwrap();
        // Ponteiro $02FF: baixo em $02FF, alto (bug) em $0200, nao $0300.
        oraculo.escrever_barramento(0x02ff, 0x00);
        oraculo.escrever_barramento(0x0200, 0xc1); // alvo real: $C100
        oraculo.escrever_barramento(0x0300, 0xc2); // isca: $C200
        let quadro = oraculo.executar_quadro();
        assert_eq!(quadro.ram[0], 0x77);
        let alvos = &oraculo.trace().saltos_indiretos[&0xc000];
        assert!(alvos.contains(&0xc100));
        assert_eq!(alvos.len(), 1);
    }

    #[test]
    fn vram_via_2006_2007_com_buffer_e_incremento() {
        let mut oraculo = oraculo_de(vec![0xea]);
        escrever_vram(&mut oraculo, 0x2000, 0xab);
        // Leitura de $2007 devolve o buffer velho; a seguinte, o dado.
        oraculo.escrever_barramento(0x2006, 0x20);
        oraculo.escrever_barramento(0x2006, 0x00);
        assert_eq!(oraculo.ler_barramento(0x2007), 0x00); // buffer inicial
        assert_eq!(oraculo.ler_barramento(0x2007), 0xab);
        // Incremento de 32 ($2000 bit 2).
        oraculo.escrever_barramento(0x2000, 0x04);
        escrever_vram(&mut oraculo, 0x2000, 0x11);
        oraculo.escrever_barramento(0x2007, 0x22); // vai para $2020
        assert_eq!(ler_vram(&mut oraculo, 0x2000), 0x11);
        assert_eq!(ler_vram(&mut oraculo, 0x2020), 0x22);
        // Efeitos registrados.
        let quadro = oraculo.fechar_quadro(0, 0, 0, 0, 0, 0, 0);
        assert!(quadro.efeitos.contains(&Efeito::EscritaPpu {
            registrador: 7,
            valor: 0xab
        }));
        assert!(quadro.efeitos.iter().any(|e| matches!(
            e,
            Efeito::LeituraPpu { registrador: 7, .. }
        )));
    }

    #[test]
    fn paleta_imediata_e_espelhos() {
        let mut oraculo = oraculo_de(vec![0xea]);
        escrever_vram(&mut oraculo, 0x3f10, 0x2a); // espelho de $3F00
        assert_eq!(oraculo.paleta()[0], 0x2a);
        // Leitura de paleta e imediata, sem buffer.
        assert_eq!(ler_vram(&mut oraculo, 0x3f00), 0x2a);
        escrever_vram(&mut oraculo, 0x3f04, 0x15);
        assert_eq!(ler_vram(&mut oraculo, 0x3f14), 0x15);
        // So 6 bits guardados.
        escrever_vram(&mut oraculo, 0x3f01, 0xff);
        assert_eq!(oraculo.paleta()[1], 0x3f);
    }

    #[test]
    fn espelhamento_de_nametable() {
        // Horizontal: $2000=$2400, $2800=$2C00, metades distintas.
        let mut oraculo = oraculo_de(vec![0xea]);
        escrever_vram(&mut oraculo, 0x2000, 0x11);
        escrever_vram(&mut oraculo, 0x2800, 0x22);
        assert_eq!(ler_vram(&mut oraculo, 0x2400), 0x11);
        assert_eq!(ler_vram(&mut oraculo, 0x2c00), 0x22);
        assert_eq!(ler_vram(&mut oraculo, 0x2000), 0x11);

        // Vertical: $2000=$2800, $2400=$2C00.
        let rom = montar_rom_com(
            &[0xea],
            &[0x40],
            &[0x40],
            Espelhamento::Vertical,
            true,
        );
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        assert_eq!(oraculo.espelhamento(), Espelhamento::Vertical);
        escrever_vram(&mut oraculo, 0x2000, 0x11);
        escrever_vram(&mut oraculo, 0x2400, 0x22);
        assert_eq!(ler_vram(&mut oraculo, 0x2800), 0x11);
        assert_eq!(ler_vram(&mut oraculo, 0x2c00), 0x22);
    }

    #[test]
    fn dma_oam_copia_e_ciclos() {
        let mut oraculo = oraculo_de(vec![0xea]);
        for i in 0..256u16 {
            oraculo.escrever_barramento(0x0200 + i, (i as u8) ^ 0x5a);
        }
        oraculo.escrever_barramento(0x2003, 0x00);
        let total_antes = oraculo.ciclos_cpu_total;
        oraculo.escrever_barramento(0x4014, 0x02);
        let esperado = if total_antes % 2 == 0 { 513 } else { 514 };
        assert_eq!(oraculo.ciclos_dma_pendentes(), esperado);
        assert_eq!(oraculo.ciclos_dma_pendentes(), 0); // consumido
        for i in 0..256usize {
            assert_eq!(oraculo.oam()[i], (i as u8) ^ 0x5a);
        }
        let quadro = oraculo.fechar_quadro(0, 0, 0, 0, 0, 0, 0);
        assert!(quadro
            .efeitos
            .contains(&Efeito::TransferirOam { pagina: 0x02 }));
    }

    #[test]
    fn joypad_leitura_serial() {
        let mut oraculo = oraculo_de(vec![0xea]);
        oraculo.definir_botoes(crate::botoes::A | crate::botoes::START | crate::botoes::DIREITA);
        oraculo.escrever_barramento(0x4016, 1);
        // Com latch alto, le sempre o A.
        assert_eq!(oraculo.ler_barramento(0x4016), 0x41);
        oraculo.escrever_barramento(0x4016, 0);
        let bits: Vec<u8> = (0..8)
            .map(|_| oraculo.ler_barramento(0x4016) & 1)
            .collect();
        // Ordem: A, B, Select, Start, Cima, Baixo, Esquerda, Direita.
        assert_eq!(bits, vec![1, 0, 0, 1, 0, 0, 0, 1]);
        assert_eq!(oraculo.ler_barramento(0x4016), 0x41); // depois: 1s
        // Joypad 2 sem botoes.
        oraculo.escrever_barramento(0x4016, 1);
        oraculo.escrever_barramento(0x4016, 0);
        assert_eq!(oraculo.ler_barramento(0x4017), 0x40);
    }

    #[test]
    fn nmi_dispara_e_conta_quadros() {
        let programa = com_loop(vec![
            0xa9, 0x80, // LDA #$80
            0x8d, 0x00, 0x20, // STA $2000 (habilita NMI)
        ]);
        let rom = montar_rom_com(
            &programa,
            &[0xe6, 0x00, 0x40], // NMI: INC $00; RTI
            &[0x40],
            Espelhamento::Horizontal,
            true,
        );
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let quadros = oraculo.executar_quadros(5, |_| 0);
        for (i, quadro) in quadros.iter().enumerate() {
            assert_eq!(quadro.numero, i as u64);
            // Um NMI por quadro, ja contado na referencia do quadro.
            assert_eq!(quadro.ram[0], (i + 1) as u8);
            assert!(
                (29_700..29_900).contains(&quadro.ciclos_cpu_no_quadro),
                "ciclos no quadro {}: {}",
                i,
                quadro.ciclos_cpu_no_quadro
            );
        }
        assert_eq!(oraculo.quadros_completos(), 5);
        assert_eq!(oraculo.trace().total_quadros, 5);
        assert!(oraculo.trace().executados.contains(&0xc200));
        assert!(oraculo.trace().contagem[&0xc200] == 5);
    }

    #[test]
    fn status_2002_limpa_vblank_e_latch() {
        let mut oraculo = oraculo_de(vec![0xea]);
        // Avanca ate dentro do vblank.
        while oraculo.posicao_ppu().0 != 245 {
            oraculo.avancar_ciclos(50);
        }
        assert_eq!(oraculo.ler_barramento(0x2002) & 0x80, 0x80);
        assert_eq!(oraculo.ler_barramento(0x2002) & 0x80, 0x00);
        // Leitura de $2002 reinicia o latch w: a proxima escrita em $2005
        // e a primeira (rolagem X fina/grossa), nao a segunda.
        oraculo.escrever_barramento(0x2005, 0xff);
        let _ = oraculo.ler_barramento(0x2002);
        oraculo.escrever_barramento(0x2005, 0x3d); // grosso X=7, fino=5
        assert_eq!(oraculo.ppu.x, 5);
        assert_eq!(oraculo.ppu.t & 0x1f, 7);
    }

    #[test]
    fn sprite0_hit_por_sobreposicao() {
        // CHR RAM: tile 1 todo opaco.
        let rom = montar_rom_com(
            &[0xea],
            &[0x40],
            &[0x40],
            Espelhamento::Horizontal,
            false,
        );
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        for linha in 0..8u16 {
            escrever_vram(&mut oraculo, 0x0010 + linha, 0xff);
            escrever_vram(&mut oraculo, 0x0018 + linha, 0xff);
        }
        // Fundo: tile (2,0) = tile 1 (pixels x=16..23, y=0..7).
        escrever_vram(&mut oraculo, 0x2002, 0x01);
        // Sprite 0: y=0 (topo=1), tile 1, x=16.
        oraculo.escrever_barramento(0x2003, 0x00);
        for valor in [0x00u8, 0x01, 0x00, 16] {
            oraculo.escrever_barramento(0x2004, valor);
        }
        // Rolagem zero, tabelas em $0000, fundo+sprites ligados.
        oraculo.escrever_barramento(0x2000, 0x00);
        oraculo.escrever_barramento(0x2005, 0x00);
        oraculo.escrever_barramento(0x2005, 0x00);
        oraculo.escrever_barramento(0x2001, 0x18);
        // Avanca ate depois do scanline 1 (primeira linha do sprite).
        while oraculo.posicao_ppu().0 != 5 {
            oraculo.avancar_ciclos(20);
        }
        assert!(oraculo.ppu.sprite0_hit);
        assert_eq!(oraculo.ler_barramento(0x2002) & 0x40, 0x40);
    }

    #[test]
    fn length_counter_e_status_4015() {
        let mut oraculo = oraculo_de(vec![0xea]);
        oraculo.escrever_barramento(0x4017, 0x40); // reinicia frame, sem IRQ
        oraculo.escrever_barramento(0x4015, 0x01); // habilita pulso 1
        oraculo.escrever_barramento(0x4000, 0x00); // halt desligado
        oraculo.escrever_barramento(0x4003, 0x18); // length indice 3 = 2
        assert_eq!(oraculo.comprimento_canal(0), 2);
        assert_eq!(oraculo.ler_barramento(0x4015) & 0x01, 0x01);
        oraculo.avancar_ciclos(8000); // meio frame em 7457
        assert_eq!(oraculo.comprimento_canal(0), 1);
        oraculo.avancar_ciclos(8000); // meio frame em 14915
        assert_eq!(oraculo.comprimento_canal(0), 0);
        assert_eq!(oraculo.ler_barramento(0x4015) & 0x01, 0x00);
        // Desabilitar zera o length na hora.
        oraculo.escrever_barramento(0x4003, 0x08); // indice 1 = 254
        assert_eq!(oraculo.comprimento_canal(0), 254);
        oraculo.escrever_barramento(0x4015, 0x00);
        assert_eq!(oraculo.comprimento_canal(0), 0);
        // Envelope: decay a partir de 15 nos quartos de frame.
        oraculo.escrever_barramento(0x4017, 0x40);
        oraculo.escrever_barramento(0x4015, 0x01);
        oraculo.escrever_barramento(0x4000, 0x00); // decay, periodo 0
        oraculo.escrever_barramento(0x4003, 0x08);
        oraculo.avancar_ciclos(3729); // quarto: inicia em 15
        assert_eq!(oraculo.volume_envelope(0), 15);
        oraculo.avancar_ciclos(3728); // quarto em 7457: decai
        assert_eq!(oraculo.volume_envelope(0), 14);
    }

    #[test]
    fn frame_irq_modo4() {
        // Nivel de barramento: flag sobe em 14915 ciclos, $4015 mostra e
        // limpa; $4017 com bit 6 inibe e limpa.
        let mut oraculo = oraculo_de(vec![0xea]);
        oraculo.escrever_barramento(0x4017, 0x00);
        oraculo.avancar_ciclos(14915);
        assert!(oraculo.irq_pendente());
        assert_eq!(oraculo.ler_barramento(0x4015) & 0x40, 0x40);
        assert!(!oraculo.irq_pendente());
        oraculo.avancar_ciclos(14915);
        assert!(oraculo.irq_pendente());
        oraculo.escrever_barramento(0x4017, 0x40);
        assert!(!oraculo.irq_pendente());

        // Nivel de CPU: CLI + handler que le $4015 e incrementa $01.
        let programa = com_loop(vec![0x58]); // CLI
        let rom = montar_rom_com(
            &programa,
            &[0x40],
            &[0xad, 0x15, 0x40, 0xe6, 0x01, 0x40], // LDA $4015; INC $01; RTI
            Espelhamento::Horizontal,
            true,
        );
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let quadro = oraculo.executar_quadro();
        assert!(quadro.ram[1] >= 1, "IRQ do frame counter nao disparou");
        assert!(quadro
            .efeitos
            .iter()
            .any(|e| matches!(e, Efeito::LeituraApu { .. })));
    }

    #[test]
    fn mapper_e_tamanhos_fora_do_suporte() {
        let mut bytes = vec![0u8; 16 + 16 * 1024 + 8 * 1024];
        bytes[0..4].copy_from_slice(b"NES\x1a");
        bytes[4] = 1;
        bytes[5] = 1;
        bytes[6] = 0x40; // mapper 4
        let rom = ines::analisar(&bytes).unwrap();
        let erro = Oraculo::novo(&rom).err().unwrap();
        assert!(erro.contains("mapper 4"), "{erro}");
    }

    #[test]
    fn roteiro_recebe_numero_do_quadro_e_hash_muda() {
        let mut oraculo = oraculo_de(vec![0xea]);
        let vistos = RefCell::new(Vec::new());
        let quadros = oraculo.executar_quadros(3, |quadro| {
            vistos.borrow_mut().push(quadro);
            0
        });
        assert_eq!(*vistos.borrow(), vec![0, 1, 2]);
        assert_eq!(quadros.len(), 3);
        // Hash de VRAM reflete escrita em nametable.
        let antes = quadros[2].hash_vram;
        escrever_vram(&mut oraculo, 0x2000, 0x99);
        let depois = oraculo.fechar_quadro(0, 0, 0, 0, 0, 0, 0);
        assert_ne!(antes, depois.hash_vram);
        assert_eq!(depois.numero, 3);
    }

    #[test]
    fn polling_vblank_com_nmi_nao_trava() {
        // Réplica do padrão do Antarctic Adventure: main espera vblank
        // por polling com NMI ligado, e o handler lê $2002 (limpando a
        // flag). Só a ordem de fase certa (relógio antes dos efeitos)
        // deixa o loop enxergar a flag; com efeitos-antes-do-relógio o
        // handler sempre limpa primeiro e o jogo trava para sempre.
        let programa = com_loop(vec![
            0xa9, 0x80, // LDA #$80
            0x8d, 0x00, 0x20, // STA $2000 (NMI ligado)
            0xe6, 0x04, // INC $04 (semáforo)
            0xad, 0x02, 0x20, // espera: LDA $2002
            0x10, 0xfb, // BPL espera
            0xc6, 0x04, // DEC $04
            0xe6, 0x05, // INC $05 (passou pelo vblank)
            0x4c, 0x05, 0xc0, // JMP $C005 (INC $04 de novo)
        ]);
        // com_loop acrescenta um JMP inalcançável; o programa já salta.
        let rom = montar_rom_com(
            &programa,
            &[0x48, 0xad, 0x02, 0x20, 0x68, 0x40], // NMI: PHA; LDA $2002; PLA; RTI
            &[0x40],
            Espelhamento::Horizontal,
            true,
        );
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let quadros = oraculo.executar_quadros(10, |_| 0);
        let passagens = quadros.last().unwrap().ram[5];
        assert!(
            passagens >= 3,
            "polling de vblank travou: so {passagens} passagens em 10 quadros"
        );
    }
}
