// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Simulador minimo e correto da CPU SM83 (Game Boy Color).
//!
//! Finalidade: verificacao do codigo gerado pelo backend do nes2gbc
//! (secao 9 do documento de arquitetura). Nao e um emulador de GBC
//! completo: nao desenha pixels nem toca som.
//! O que ele garante e o que a verificacao opcode a opcode precisa:
//! todos os opcodes oficiais (incluindo o prefixo CB) com flags e
//! ciclos exatos, mapa de memoria MBC5/GBC, registradores de IO com o
//! comportamento observavel relevante (LY avancando, VBlank, joypad,
//! paletas com auto-incremento, KEY1/STOP) e interrupcoes com a
//! prioridade e o atraso do EI corretos.
//!
//! Limites documentados:
//! - Timer (FF05-FF07) e serial (FF01/FF02) sao apenas guardados; nao
//!   geram interrupcao de timer nem transferencia serial.
//! - HDMA (FF51-FF55): modo HBlank transfere 16 bytes por HBlank ao
//!   longo do tempo; GDMA transfere na hora consumindo ciclos. FF55
//!   reflete os blocos restantes (0xFF quando inativo).
//! - STAT: o modo (bits 0-1) e derivado de LY e da posicao na linha de
//!   forma aproximada (80/172/204 ciclos), sem os atrasos finos de PPU.
//! - HALT com interrupcao pendente e IME=0 acorda sem reproduzir o
//!   "HALT bug" (o byte seguinte nao e executado duas vezes).
//! - STOP sem KEY1 preparado se comporta como HALT.
//! - VRAM bloqueada no modo 3, OAM nos modos 2/3 e paletas BCPD/OCPD
//!   no modo 3 (LCD ligada): leitura devolve 0xFF, escrita e ignorada,
//!   como no hardware. LCD desligada libera tudo.
//! - RAM externa MBC5 de 32 KiB (4 bancos de 8 KiB via 4000-5FFF), so
//!   acessivel apos enable 0x0A em 0000-1FFF; sem enable le 0xFF.
//! - Em velocidade dupla, LY avanca com metade dos ciclos de CPU.

pub const FLAG_Z: u8 = 0x80;
pub const FLAG_N: u8 = 0x40;
pub const FLAG_H: u8 = 0x20;
pub const FLAG_C: u8 = 0x10;

const CICLOS_POR_LINHA: u32 = 456;
const LINHAS_POR_QUADRO: u8 = 154;
const PRIMEIRA_LINHA_VBLANK: u8 = 144;

pub struct Simulador {
    pub a: u8,
    pub f: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub e: u8,
    pub h: u8,
    pub l: u8,
    pub sp: u16,
    pub pc: u16,
    pub ciclos: u64,

    rom: Vec<u8>,
    banco_rom: u16,
    vram: [[u8; 8192]; 2],
    banco_vram: usize,
    ram_externa: Vec<u8>,
    banco_ram_externa: usize,
    ram_externa_habilitada: bool,
    hdma_ativo: bool,
    hdma_origem: u16,
    hdma_destino: u16,
    hdma_blocos_restantes: u16,
    wram: [u8; 32768],
    banco_wram: usize,
    oam: [u8; 160],
    io: [u8; 128],
    hram: [u8; 127],
    ie: u8,
    if_reg: u8,

    botoes: u8,
    selecao_joypad: u8,
    divisor: u16,
    ly: u8,
    lyc: u8,
    ciclos_na_linha: u32,
    resto_velocidade: u32,
    lcdc: u8,
    stat_escrito: u8,
    paleta_fundo: [u8; 64],
    paleta_objeto: [u8; 64],
    bcps: u8,
    ocps: u8,
    velocidade_dupla: bool,
    key1_preparado: bool,

    ime: bool,
    ei_pendente: bool,
    parado: bool,
}

impl Simulador {
    /// Comeca como logo apos o boot do GBC, de forma aproximada:
    /// pc=0x0100 (entrada do cartucho), sp=0xFFFE, f=0xB0, LCD ligada
    /// (LCDC=0x91), LY=0 e os demais registradores zerados. Quem
    /// verifica codigo gerado nao deve depender de outros valores de
    /// pos-boot alem destes.
    pub fn novo(mut rom_gbc: Vec<u8>) -> Simulador {
        // ROM menor que 32 KiB e completada com zeros; o cabecalho do
        // cartucho nao e validado (a verificacao monta ROMs falsas).
        if rom_gbc.len() < 32768 {
            rom_gbc.resize(32768, 0);
        }
        let mut io = [0xffu8; 128];
        io[0x01] = 0x00; // FF01 serial
        io[0x02] = 0x7e; // FF02 serial controle
        io[0x05] = 0x00; // FF05 TIMA
        io[0x06] = 0x00; // FF06 TMA
        io[0x07] = 0xf8; // FF07 TAC
        io[0x40] = 0x91; // FF40 LCDC
        io[0x42] = 0x00; // FF42 SCY
        io[0x43] = 0x00; // FF43 SCX
        io[0x47] = 0xfc; // FF47 BGP
        io[0x48] = 0xff; // FF48 OBP0
        io[0x49] = 0xff; // FF49 OBP1
        io[0x4a] = 0x00; // FF4A WY
        io[0x4b] = 0x00; // FF4B WX
        Simulador {
            a: 0,
            f: 0xb0,
            b: 0,
            c: 0,
            d: 0,
            e: 0,
            h: 0,
            l: 0,
            sp: 0xfffe,
            pc: 0x0100,
            ciclos: 0,
            rom: rom_gbc,
            banco_rom: 1,
            vram: [[0; 8192]; 2],
            banco_vram: 0,
            ram_externa: vec![0; 4 * 8192],
            banco_ram_externa: 0,
            ram_externa_habilitada: false,
            hdma_ativo: false,
            hdma_origem: 0,
            hdma_destino: 0x8000,
            hdma_blocos_restantes: 0,
            wram: [0; 32768],
            banco_wram: 1,
            oam: [0; 160],
            io,
            hram: [0; 127],
            ie: 0,
            if_reg: 0,
            botoes: 0,
            selecao_joypad: 0x30,
            divisor: 0,
            ly: 0,
            lyc: 0,
            ciclos_na_linha: 0,
            resto_velocidade: 0,
            lcdc: 0x91,
            stat_escrito: 0,
            paleta_fundo: [0; 64],
            paleta_objeto: [0; 64],
            bcps: 0,
            ocps: 0,
            velocidade_dupla: false,
            key1_preparado: false,
            ime: false,
            ei_pendente: false,
            parado: false,
        }
    }

    /// Botoes pressionados: bit0=A, 1=B, 2=Select, 3=Start, 4=Direita,
    /// 5=Esquerda, 6=Cima, 7=Baixo (1 = pressionado). A leitura de
    /// $FF00 converte para ativo baixo conforme a selecao P14/P15.
    pub fn definir_joypad(&mut self, botoes: u8) {
        self.botoes = botoes;
    }

    fn numero_bancos_rom(&self) -> usize {
        (self.rom.len() / 16384).max(1)
    }

    fn byte_rom(&self, banco: usize, endereco: u16) -> u8 {
        let banco = banco % self.numero_bancos_rom();
        let deslocamento = banco * 16384 + (endereco as usize & 0x3fff);
        self.rom.get(deslocamento).copied().unwrap_or(0xff)
    }

    /// Modo atual da PPU (0=HBlank, 1=VBlank, 2=OAM, 3=desenho).
    /// LCD desligada conta como modo 0 e libera VRAM/OAM/paletas.
    fn modo_ppu(&self) -> u8 {
        if self.lcdc & 0x80 == 0 {
            0
        } else if self.ly >= PRIMEIRA_LINHA_VBLANK {
            1
        } else if self.ciclos_na_linha < 80 {
            2
        } else if self.ciclos_na_linha < 252 {
            3
        } else {
            0
        }
    }

    /// Diagnostico: banco MBC5 mapeado em $4000-$7FFF.
    pub fn banco_rom_atual(&self) -> u16 {
        if self.banco_rom == 0 { 1 } else { self.banco_rom }
    }

    /// Diagnostico: le WRAM de um banco especifico sem trocar o banco atual.
    pub fn ler_wram_banco(&self, banco: usize, endereco: u16) -> u8 {
        if (0xd000..0xe000).contains(&endereco) {
            self.wram[banco * 4096 + (endereco - 0xd000) as usize]
        } else {
            self.ler(endereco)
        }
    }

    pub fn ler(&self, endereco: u16) -> u8 {
        match endereco {
            0x0000..=0x3fff => self.byte_rom(0, endereco),
            0x4000..=0x7fff => {
                let banco = if self.banco_rom == 0 { 1 } else { self.banco_rom };
                self.byte_rom(banco as usize, endereco)
            }
            0x8000..=0x9fff => {
                if self.modo_ppu() == 3 {
                    0xff
                } else {
                    self.vram[self.banco_vram][(endereco - 0x8000) as usize]
                }
            }
            0xa000..=0xbfff => {
                if !self.ram_externa_habilitada {
                    0xff
                } else {
                    self.ram_externa
                        [self.banco_ram_externa * 8192 + (endereco - 0xa000) as usize]
                }
            }
            0xc000..=0xcfff => self.wram[(endereco - 0xc000) as usize],
            0xd000..=0xdfff => self.wram[self.banco_wram * 4096 + (endereco - 0xd000) as usize],
            // Espelho de C000-DDFF.
            0xe000..=0xfdff => self.ler(endereco - 0x2000),
            0xfe00..=0xfe9f => {
                if matches!(self.modo_ppu(), 2 | 3) {
                    0xff
                } else {
                    self.oam[(endereco - 0xfe00) as usize]
                }
            }
            0xfea0..=0xfeff => 0xff,
            0xff00..=0xff7f => self.ler_io(endereco),
            0xff80..=0xfffe => self.hram[(endereco - 0xff80) as usize],
            0xffff => self.ie,
        }
    }

    pub fn escrever(&mut self, endereco: u16, valor: u8) {
        match endereco {
            // MBC5: 0000-1FFF e o enable da RAM externa (0x0A no
            // nibble baixo liga; qualquer outro valor desliga).
            0x0000..=0x1fff => {
                self.ram_externa_habilitada = valor & 0x0f == 0x0a;
            }
            0x2000..=0x2fff => {
                self.banco_rom = (self.banco_rom & 0x100) | valor as u16;
            }
            0x3000..=0x3fff => {
                self.banco_rom = (self.banco_rom & 0x0ff) | ((valor as u16 & 1) << 8);
            }
            0x4000..=0x5fff => {
                // RAM de 32 KiB: 4 bancos de 8 KiB.
                self.banco_ram_externa = (valor & 0x03) as usize;
            }
            0x6000..=0x7fff => {}
            0x8000..=0x9fff => {
                if self.modo_ppu() != 3 {
                    self.vram[self.banco_vram][(endereco - 0x8000) as usize] = valor;
                }
            }
            0xa000..=0xbfff => {
                if self.ram_externa_habilitada {
                    self.ram_externa
                        [self.banco_ram_externa * 8192 + (endereco - 0xa000) as usize] = valor;
                }
            }
            0xc000..=0xcfff => self.wram[(endereco - 0xc000) as usize] = valor,
            0xd000..=0xdfff => {
                self.wram[self.banco_wram * 4096 + (endereco - 0xd000) as usize] = valor;
            }
            0xe000..=0xfdff => self.escrever(endereco - 0x2000, valor),
            0xfe00..=0xfe9f => {
                if !matches!(self.modo_ppu(), 2 | 3) {
                    self.oam[(endereco - 0xfe00) as usize] = valor;
                }
            }
            0xfea0..=0xfeff => {}
            0xff00..=0xff7f => self.escrever_io(endereco, valor),
            0xff80..=0xfffe => self.hram[(endereco - 0xff80) as usize] = valor,
            0xffff => self.ie = valor,
        }
    }

    fn ler_io(&self, endereco: u16) -> u8 {
        match endereco {
            0xff00 => {
                let mut nibble = 0x0fu8;
                // P14 (bit4=0) seleciona direcoes; P15 (bit5=0) botoes.
                // Ambos selecionados: vale a combinacao (AND ativo baixo).
                if self.selecao_joypad & 0x10 == 0 {
                    let direcoes = (self.botoes >> 4) & 0x0f;
                    nibble &= !direcoes;
                }
                if self.selecao_joypad & 0x20 == 0 {
                    let botoes = self.botoes & 0x0f;
                    nibble &= !botoes;
                }
                0xc0 | self.selecao_joypad | (nibble & 0x0f)
            }
            0xff04 => (self.divisor >> 8) as u8,
            0xff0f => 0xe0 | (self.if_reg & 0x1f),
            0xff40 => self.lcdc,
            0xff41 => {
                let modo = self.modo_ppu();
                let coincidencia = if self.ly == self.lyc { 0x04 } else { 0 };
                0x80 | self.stat_escrito | coincidencia | modo
            }
            0xff44 => {
                if self.lcdc & 0x80 == 0 {
                    0
                } else {
                    self.ly
                }
            }
            0xff45 => self.lyc,
            0xff4d => {
                0x7e | if self.velocidade_dupla { 0x80 } else { 0 }
                    | if self.key1_preparado { 0x01 } else { 0 }
            }
            0xff4f => 0xfe | self.banco_vram as u8,
            0xff68 => self.bcps,
            0xff69 => {
                if self.modo_ppu() == 3 {
                    0xff
                } else {
                    self.paleta_fundo[(self.bcps & 0x3f) as usize]
                }
            }
            0xff6a => self.ocps,
            0xff6b => {
                if self.modo_ppu() == 3 {
                    0xff
                } else {
                    self.paleta_objeto[(self.ocps & 0x3f) as usize]
                }
            }
            0xff55 => {
                if self.hdma_ativo {
                    ((self.hdma_blocos_restantes - 1) & 0x7f) as u8
                } else {
                    0xff
                }
            }
            0xff70 => 0xf8 | self.banco_wram as u8,
            _ => self.io[(endereco - 0xff00) as usize],
        }
    }

    fn escrever_io(&mut self, endereco: u16, valor: u8) {
        match endereco {
            0xff00 => self.selecao_joypad = valor & 0x30,
            0xff04 => self.divisor = 0,
            0xff0f => self.if_reg = valor & 0x1f,
            0xff40 => {
                self.lcdc = valor;
                self.io[0x40] = valor;
                if valor & 0x80 == 0 {
                    self.ly = 0;
                    self.ciclos_na_linha = 0;
                }
            }
            0xff41 => {
                self.stat_escrito = valor & 0x78;
                self.verificar_coincidencia_lyc();
            }
            0xff44 => {} // LY e somente leitura
            0xff45 => {
                self.lyc = valor;
                self.verificar_coincidencia_lyc();
            }
            0xff46 => {
                // DMA de OAM: copia 160 bytes de valor<<8 para a OAM.
                self.io[0x46] = valor;
                let origem = (valor as u16) << 8;
                for i in 0..160u16 {
                    let byte = self.ler(origem.wrapping_add(i));
                    self.oam[i as usize] = byte;
                }
            }
            0xff4d => self.key1_preparado = valor & 0x01 != 0,
            0xff4f => self.banco_vram = (valor & 0x01) as usize,
            0xff55 => {
                if self.hdma_ativo && valor & 0x80 == 0 {
                    // Escrita com bit7=0 durante HDMA HBlank cancela.
                    self.hdma_ativo = false;
                    self.hdma_blocos_restantes = 0;
                } else {
                    self.hdma_origem =
                        ((self.io[0x51] as u16) << 8) | (self.io[0x52] & 0xf0) as u16;
                    self.hdma_destino = 0x8000
                        | (((self.io[0x53] & 0x1f) as u16) << 8)
                        | (self.io[0x54] & 0xf0) as u16;
                    self.hdma_blocos_restantes = (valor & 0x7f) as u16 + 1;
                    if valor & 0x80 != 0 {
                        // Modo HBlank: um bloco de 16 bytes por HBlank,
                        // transferido em avancar_tempo.
                        self.hdma_ativo = true;
                    } else {
                        // GDMA: transfere tudo na hora, mas a CPU fica
                        // parada: 8 ciclos por bloco.
                        let blocos = self.hdma_blocos_restantes;
                        for _ in 0..blocos {
                            self.transferir_bloco_hdma();
                        }
                        self.avancar_tempo(blocos as u32 * 8);
                    }
                }
            }
            0xff68 => self.bcps = valor,
            0xff69 => {
                if self.modo_ppu() != 3 {
                    self.paleta_fundo[(self.bcps & 0x3f) as usize] = valor;
                    if self.bcps & 0x80 != 0 {
                        self.bcps = 0x80 | ((self.bcps.wrapping_add(1)) & 0x3f);
                    }
                }
            }
            0xff6a => self.ocps = valor,
            0xff6b => {
                if self.modo_ppu() != 3 {
                    self.paleta_objeto[(self.ocps & 0x3f) as usize] = valor;
                    if self.ocps & 0x80 != 0 {
                        self.ocps = 0x80 | ((self.ocps.wrapping_add(1)) & 0x3f);
                    }
                }
            }
            0xff70 => {
                let banco = (valor & 0x07) as usize;
                self.banco_wram = if banco == 0 { 1 } else { banco };
            }
            // Inclui serial, timer, audio, SCY/SCX, BGP/OBP e WY/WX.
            _ => self.io[(endereco - 0xff00) as usize] = valor,
        }
    }

    fn verificar_coincidencia_lyc(&mut self) {
        if self.ly == self.lyc && self.stat_escrito & 0x40 != 0 {
            self.if_reg |= 0x02;
        }
    }

    fn interrupcao_pendente(&self) -> u8 {
        self.ie & self.if_reg & 0x1f
    }

    /// Transfere um bloco de 16 bytes do HDMA para a VRAM (banco atual).
    fn transferir_bloco_hdma(&mut self) {
        for i in 0..16u16 {
            let byte = self.ler(self.hdma_origem.wrapping_add(i));
            let alvo = self.hdma_destino.wrapping_add(i);
            if (0x8000..0xa000).contains(&alvo) {
                self.vram[self.banco_vram][(alvo - 0x8000) as usize] = byte;
            }
        }
        self.hdma_origem = self.hdma_origem.wrapping_add(16);
        self.hdma_destino = 0x8000 | (self.hdma_destino.wrapping_add(16) & 0x1fff);
        self.hdma_blocos_restantes = self.hdma_blocos_restantes.saturating_sub(1);
        if self.hdma_blocos_restantes == 0 {
            self.hdma_ativo = false;
        }
    }

    fn avancar_tempo(&mut self, ciclos: u32) {
        self.ciclos += ciclos as u64;
        self.divisor = self.divisor.wrapping_add(ciclos as u16);
        if self.lcdc & 0x80 == 0 {
            return;
        }
        // Em velocidade dupla a PPU anda na metade dos ciclos de CPU.
        let ciclos_ppu = if self.velocidade_dupla {
            let total = self.resto_velocidade + ciclos;
            self.resto_velocidade = total % 2;
            total / 2
        } else {
            ciclos
        };
        // Avanca por trechos ate as fronteiras de modo (80/252/456)
        // para o HDMA HBlank disparar ao entrar no modo 0.
        let mut restante = ciclos_ppu;
        while restante > 0 {
            let fronteira = if self.ciclos_na_linha < 80 {
                80
            } else if self.ciclos_na_linha < 252 {
                252
            } else {
                CICLOS_POR_LINHA
            };
            let trecho = restante.min(fronteira - self.ciclos_na_linha);
            self.ciclos_na_linha += trecho;
            restante -= trecho;
            if self.ciclos_na_linha == 252
                && self.ly < PRIMEIRA_LINHA_VBLANK
                && self.hdma_ativo
            {
                self.transferir_bloco_hdma();
            }
            if self.ciclos_na_linha >= CICLOS_POR_LINHA {
                self.ciclos_na_linha -= CICLOS_POR_LINHA;
                self.ly = (self.ly + 1) % LINHAS_POR_QUADRO;
                if self.ly == PRIMEIRA_LINHA_VBLANK {
                    self.if_reg |= 0x01;
                }
                self.verificar_coincidencia_lyc();
            }
        }
    }

    fn disparar_interrupcao(&mut self) -> u32 {
        let pendente = self.interrupcao_pendente();
        debug_assert!(pendente != 0);
        let bit = pendente.trailing_zeros() as u8;
        self.if_reg &= !(1 << bit);
        self.ime = false;
        self.ei_pendente = false;
        self.parado = false;
        let pc = self.pc;
        self.empilhar(pc);
        self.pc = 0x0040 + (bit as u16) * 8;
        self.avancar_tempo(20);
        20
    }

    /// Executa uma instrucao (ou o disparo de uma interrupcao, ou um
    /// ciclo de espera em HALT/STOP) e devolve os ciclos gastos.
    pub fn passo(&mut self) -> Result<u32, String> {
        if self.parado {
            if self.interrupcao_pendente() == 0 {
                self.avancar_tempo(4);
                return Ok(4);
            }
            self.parado = false;
            if self.ime {
                return Ok(self.disparar_interrupcao());
            }
            // IME=0: acorda e executa a proxima instrucao normalmente.
        } else if self.ime && self.interrupcao_pendente() != 0 {
            return Ok(self.disparar_interrupcao());
        }
        let ativar_ime_apos = self.ei_pendente;
        let ciclos = self.executar_instrucao()?;
        self.avancar_tempo(ciclos);
        // EI so liga o IME depois da instrucao seguinte. Se essa
        // instrucao foi DI, ei_pendente ja foi limpo e nao ligamos.
        if ativar_ime_apos && self.ei_pendente {
            self.ime = true;
            self.ei_pendente = false;
        }
        Ok(ciclos)
    }

    pub fn executar_passos(&mut self, quantidade: usize) -> Result<(), String> {
        for _ in 0..quantidade {
            self.passo()?;
        }
        Ok(())
    }
}

impl Simulador {
    // ---------- registradores e flags ----------

    fn definir_flag(&mut self, flag: u8, ligada: bool) {
        if ligada {
            self.f |= flag;
        } else {
            self.f &= !flag;
        }
        self.f &= 0xf0;
    }

    fn flag(&self, flag: u8) -> bool {
        self.f & flag != 0
    }

    fn definir_flags_zn(&mut self, valor: u8) {
        self.definir_flag(FLAG_Z, valor == 0);
        self.definir_flag(FLAG_N, false);
    }

    fn bc(&self) -> u16 {
        ((self.b as u16) << 8) | self.c as u16
    }
    fn de(&self) -> u16 {
        ((self.d as u16) << 8) | self.e as u16
    }
    fn hl(&self) -> u16 {
        ((self.h as u16) << 8) | self.l as u16
    }
    fn definir_bc(&mut self, valor: u16) {
        self.b = (valor >> 8) as u8;
        self.c = valor as u8;
    }
    fn definir_de(&mut self, valor: u16) {
        self.d = (valor >> 8) as u8;
        self.e = valor as u8;
    }
    fn definir_hl(&mut self, valor: u16) {
        self.h = (valor >> 8) as u8;
        self.l = valor as u8;
    }

    /// Indice de registrador de 8 bits: 0=B 1=C 2=D 3=E 4=H 5=L 6=(HL) 7=A.
    fn ler_reg(&self, indice: u8) -> u8 {
        match indice {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => self.h,
            5 => self.l,
            6 => self.ler(self.hl()),
            _ => self.a,
        }
    }

    fn escrever_reg(&mut self, indice: u8, valor: u8) {
        match indice {
            0 => self.b = valor,
            1 => self.c = valor,
            2 => self.d = valor,
            3 => self.e = valor,
            4 => self.h = valor,
            5 => self.l = valor,
            6 => {
                let endereco = self.hl();
                self.escrever(endereco, valor);
            }
            _ => self.a = valor,
        }
    }

    /// Par de 16 bits: 0=BC 1=DE 2=HL 3=SP (ou AF, conforme o opcode).
    fn ler_par(&self, indice: u8) -> u16 {
        match indice {
            0 => self.bc(),
            1 => self.de(),
            2 => self.hl(),
            _ => self.sp,
        }
    }

    fn escrever_par(&mut self, indice: u8, valor: u16) {
        match indice {
            0 => self.definir_bc(valor),
            1 => self.definir_de(valor),
            2 => self.definir_hl(valor),
            _ => self.sp = valor,
        }
    }

    fn condicao(&self, indice: u8) -> bool {
        match indice {
            0 => !self.flag(FLAG_Z),
            1 => self.flag(FLAG_Z),
            2 => !self.flag(FLAG_C),
            _ => self.flag(FLAG_C),
        }
    }

    fn buscar_byte(&mut self) -> u8 {
        let byte = self.ler(self.pc);
        self.pc = self.pc.wrapping_add(1);
        byte
    }

    fn buscar_palavra(&mut self) -> u16 {
        let baixo = self.buscar_byte() as u16;
        let alto = self.buscar_byte() as u16;
        (alto << 8) | baixo
    }

    fn empilhar(&mut self, valor: u16) {
        self.sp = self.sp.wrapping_sub(1);
        self.escrever(self.sp, (valor >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1);
        self.escrever(self.sp, valor as u8);
    }

    fn desempilhar(&mut self) -> u16 {
        let baixo = self.ler(self.sp) as u16;
        self.sp = self.sp.wrapping_add(1);
        let alto = self.ler(self.sp) as u16;
        self.sp = self.sp.wrapping_add(1);
        (alto << 8) | baixo
    }

    // ---------- aritmetica ----------

    fn somar_a(&mut self, valor: u8, com_carry: bool) {
        let carry = if com_carry && self.flag(FLAG_C) { 1u16 } else { 0 };
        let resultado = self.a as u16 + valor as u16 + carry;
        self.definir_flag(FLAG_H, (self.a & 0x0f) + (valor & 0x0f) + carry as u8 > 0x0f);
        self.definir_flag(FLAG_C, resultado > 0xff);
        self.a = resultado as u8;
        self.definir_flags_zn(self.a);
    }

    fn subtrair_a(&mut self, valor: u8, com_carry: bool, guardar: bool) {
        let carry = if com_carry && self.flag(FLAG_C) { 1i16 } else { 0 };
        let resultado = self.a as i16 - valor as i16 - carry;
        self.definir_flag(FLAG_H, (self.a & 0x0f) as i16 - (valor & 0x0f) as i16 - carry < 0);
        self.definir_flag(FLAG_C, resultado < 0);
        self.definir_flag(FLAG_N, true);
        self.definir_flag(FLAG_Z, resultado as u8 == 0);
        if guardar {
            self.a = resultado as u8;
        }
    }

    /// Grupo ALU: 0=ADD 1=ADC 2=SUB 3=SBC 4=AND 5=XOR 6=OR 7=CP.
    fn alu(&mut self, operacao: u8, valor: u8) {
        match operacao {
            0 => self.somar_a(valor, false),
            1 => self.somar_a(valor, true),
            2 => self.subtrair_a(valor, false, true),
            3 => self.subtrair_a(valor, true, true),
            4 => {
                self.a &= valor;
                self.definir_flags_zn(self.a);
                self.definir_flag(FLAG_H, true);
                self.definir_flag(FLAG_C, false);
            }
            5 => {
                self.a ^= valor;
                self.definir_flags_zn(self.a);
                self.definir_flag(FLAG_H, false);
                self.definir_flag(FLAG_C, false);
            }
            6 => {
                self.a |= valor;
                self.definir_flags_zn(self.a);
                self.definir_flag(FLAG_H, false);
                self.definir_flag(FLAG_C, false);
            }
            _ => self.subtrair_a(valor, false, false),
        }
    }

    fn incrementar(&mut self, valor: u8) -> u8 {
        let resultado = valor.wrapping_add(1);
        self.definir_flag(FLAG_H, valor & 0x0f == 0x0f);
        self.definir_flags_zn(resultado);
        resultado
    }

    fn decrementar(&mut self, valor: u8) -> u8 {
        let resultado = valor.wrapping_sub(1);
        self.definir_flag(FLAG_H, valor & 0x0f == 0x00);
        self.definir_flag(FLAG_Z, resultado == 0);
        self.definir_flag(FLAG_N, true);
        resultado
    }

    fn somar_hl(&mut self, valor: u16) {
        let hl = self.hl();
        let resultado = hl as u32 + valor as u32;
        self.definir_flag(FLAG_N, false);
        self.definir_flag(FLAG_H, (hl & 0x0fff) + (valor & 0x0fff) > 0x0fff);
        self.definir_flag(FLAG_C, resultado > 0xffff);
        self.definir_hl(resultado as u16);
    }

    /// ADD SP,e8 e LD HL,SP+e8: flags vem da soma do byte baixo.
    fn somar_sp_deslocamento(&mut self, deslocamento: i8) -> u16 {
        let e = deslocamento as u8;
        self.definir_flag(FLAG_Z, false);
        self.definir_flag(FLAG_N, false);
        self.definir_flag(FLAG_H, (self.sp & 0x0f) + (e as u16 & 0x0f) > 0x0f);
        self.definir_flag(FLAG_C, (self.sp & 0xff) + e as u16 > 0xff);
        self.sp.wrapping_add(deslocamento as i16 as u16)
    }

    fn daa(&mut self) {
        let mut ajuste = 0u8;
        let mut carry = self.flag(FLAG_C);
        if self.flag(FLAG_H) || (!self.flag(FLAG_N) && self.a & 0x0f > 9) {
            ajuste |= 0x06;
        }
        if self.flag(FLAG_C) || (!self.flag(FLAG_N) && self.a > 0x99) {
            ajuste |= 0x60;
            carry = true;
        }
        if self.flag(FLAG_N) {
            self.a = self.a.wrapping_sub(ajuste);
        } else {
            self.a = self.a.wrapping_add(ajuste);
        }
        self.definir_flag(FLAG_Z, self.a == 0);
        self.definir_flag(FLAG_H, false);
        self.definir_flag(FLAG_C, carry);
    }

    // ---------- prefixo CB ----------

    fn executar_cb(&mut self) -> u32 {
        let opcode = self.buscar_byte();
        let indice = opcode & 0x07;
        let grupo = opcode >> 6;
        let operacao = (opcode >> 3) & 0x07;
        let eh_hl = indice == 6;
        match grupo {
            0 => {
                let valor = self.ler_reg(indice);
                let carry_antigo = self.flag(FLAG_C);
                let (resultado, carry) = match operacao {
                    0 => (valor.rotate_left(1), valor & 0x80 != 0),   // RLC
                    1 => (valor.rotate_right(1), valor & 0x01 != 0),  // RRC
                    2 => ((valor << 1) | carry_antigo as u8, valor & 0x80 != 0), // RL
                    3 => ((valor >> 1) | ((carry_antigo as u8) << 7), valor & 0x01 != 0), // RR
                    4 => (valor << 1, valor & 0x80 != 0),             // SLA
                    5 => (((valor as i8) >> 1) as u8, valor & 0x01 != 0), // SRA
                    6 => (valor.rotate_left(4), false),               // SWAP
                    _ => (valor >> 1, valor & 0x01 != 0),             // SRL
                };
                self.escrever_reg(indice, resultado);
                self.definir_flags_zn(resultado);
                self.definir_flag(FLAG_H, false);
                self.definir_flag(FLAG_C, carry);
                if eh_hl { 16 } else { 8 }
            }
            1 => {
                // BIT
                let valor = self.ler_reg(indice);
                self.definir_flag(FLAG_Z, valor & (1 << operacao) == 0);
                self.definir_flag(FLAG_N, false);
                self.definir_flag(FLAG_H, true);
                if eh_hl { 12 } else { 8 }
            }
            2 => {
                // RES
                let valor = self.ler_reg(indice) & !(1 << operacao);
                self.escrever_reg(indice, valor);
                if eh_hl { 16 } else { 8 }
            }
            _ => {
                // SET
                let valor = self.ler_reg(indice) | (1 << operacao);
                self.escrever_reg(indice, valor);
                if eh_hl { 16 } else { 8 }
            }
        }
    }

    // ---------- instrucao principal ----------

    fn executar_instrucao(&mut self) -> Result<u32, String> {
        let endereco_opcode = self.pc;
        let opcode = self.buscar_byte();

        // LD r,r' e HALT
        if (0x40..=0x7f).contains(&opcode) {
            if opcode == 0x76 {
                // HALT: com pendencia e IME=0 nao para (sem HALT bug).
                if !(self.interrupcao_pendente() != 0 && !self.ime) {
                    self.parado = true;
                }
                return Ok(4);
            }
            let destino = (opcode >> 3) & 0x07;
            let origem = opcode & 0x07;
            let valor = self.ler_reg(origem);
            self.escrever_reg(destino, valor);
            return Ok(if destino == 6 || origem == 6 { 8 } else { 4 });
        }
        // ALU A,r
        if (0x80..=0xbf).contains(&opcode) {
            let operacao = (opcode >> 3) & 0x07;
            let origem = opcode & 0x07;
            let valor = self.ler_reg(origem);
            self.alu(operacao, valor);
            return Ok(if origem == 6 { 8 } else { 4 });
        }

        let ciclos = match opcode {
            0x00 => 4, // NOP
            0x10 => {
                // STOP (2 bytes). Com KEY1 preparado troca a velocidade;
                // senao se comporta como HALT (documentado no topo).
                let _ = self.buscar_byte();
                self.divisor = 0;
                if self.key1_preparado {
                    self.key1_preparado = false;
                    self.velocidade_dupla = !self.velocidade_dupla;
                } else if !(self.interrupcao_pendente() != 0 && !self.ime) {
                    self.parado = true;
                }
                4
            }
            // LD rr,d16 / INC rr / DEC rr / ADD HL,rr
            0x01 | 0x11 | 0x21 | 0x31 => {
                let valor = self.buscar_palavra();
                self.escrever_par((opcode >> 4) & 0x03, valor);
                12
            }
            0x03 | 0x13 | 0x23 | 0x33 => {
                let indice = (opcode >> 4) & 0x03;
                let valor = self.ler_par(indice).wrapping_add(1);
                self.escrever_par(indice, valor);
                8
            }
            0x0b | 0x1b | 0x2b | 0x3b => {
                let indice = (opcode >> 4) & 0x03;
                let valor = self.ler_par(indice).wrapping_sub(1);
                self.escrever_par(indice, valor);
                8
            }
            0x09 | 0x19 | 0x29 | 0x39 => {
                let valor = self.ler_par((opcode >> 4) & 0x03);
                self.somar_hl(valor);
                8
            }
            // INC r / DEC r / LD r,d8
            0x04 | 0x0c | 0x14 | 0x1c | 0x24 | 0x2c | 0x34 | 0x3c => {
                let indice = (opcode >> 3) & 0x07;
                let valor = self.incrementar(self.ler_reg(indice));
                self.escrever_reg(indice, valor);
                if indice == 6 { 12 } else { 4 }
            }
            0x05 | 0x0d | 0x15 | 0x1d | 0x25 | 0x2d | 0x35 | 0x3d => {
                let indice = (opcode >> 3) & 0x07;
                let valor = self.decrementar(self.ler_reg(indice));
                self.escrever_reg(indice, valor);
                if indice == 6 { 12 } else { 4 }
            }
            0x06 | 0x0e | 0x16 | 0x1e | 0x26 | 0x2e | 0x36 | 0x3e => {
                let indice = (opcode >> 3) & 0x07;
                let valor = self.buscar_byte();
                self.escrever_reg(indice, valor);
                if indice == 6 { 12 } else { 8 }
            }
            // Rotacoes do acumulador: Z sempre 0.
            0x07 => {
                let carry = self.a & 0x80 != 0;
                self.a = self.a.rotate_left(1);
                self.f = if carry { FLAG_C } else { 0 };
                4
            }
            0x0f => {
                let carry = self.a & 0x01 != 0;
                self.a = self.a.rotate_right(1);
                self.f = if carry { FLAG_C } else { 0 };
                4
            }
            0x17 => {
                let carry_antigo = self.flag(FLAG_C);
                let carry = self.a & 0x80 != 0;
                self.a = (self.a << 1) | carry_antigo as u8;
                self.f = if carry { FLAG_C } else { 0 };
                4
            }
            0x1f => {
                let carry_antigo = self.flag(FLAG_C);
                let carry = self.a & 0x01 != 0;
                self.a = (self.a >> 1) | ((carry_antigo as u8) << 7);
                self.f = if carry { FLAG_C } else { 0 };
                4
            }
            0x08 => {
                let endereco = self.buscar_palavra();
                self.escrever(endereco, self.sp as u8);
                self.escrever(endereco.wrapping_add(1), (self.sp >> 8) as u8);
                20
            }
            0x02 => {
                let endereco = self.bc();
                self.escrever(endereco, self.a);
                8
            }
            0x12 => {
                let endereco = self.de();
                self.escrever(endereco, self.a);
                8
            }
            0x0a => {
                self.a = self.ler(self.bc());
                8
            }
            0x1a => {
                self.a = self.ler(self.de());
                8
            }
            0x22 => {
                let endereco = self.hl();
                self.escrever(endereco, self.a);
                self.definir_hl(endereco.wrapping_add(1));
                8
            }
            0x2a => {
                let endereco = self.hl();
                self.a = self.ler(endereco);
                self.definir_hl(endereco.wrapping_add(1));
                8
            }
            0x32 => {
                let endereco = self.hl();
                self.escrever(endereco, self.a);
                self.definir_hl(endereco.wrapping_sub(1));
                8
            }
            0x3a => {
                let endereco = self.hl();
                self.a = self.ler(endereco);
                self.definir_hl(endereco.wrapping_sub(1));
                8
            }
            0x18 => {
                let deslocamento = self.buscar_byte() as i8;
                self.pc = self.pc.wrapping_add(deslocamento as i16 as u16);
                12
            }
            0x20 | 0x28 | 0x30 | 0x38 => {
                let deslocamento = self.buscar_byte() as i8;
                if self.condicao((opcode >> 3) & 0x03) {
                    self.pc = self.pc.wrapping_add(deslocamento as i16 as u16);
                    12
                } else {
                    8
                }
            }
            0x27 => {
                self.daa();
                4
            }
            0x2f => {
                self.a = !self.a;
                self.definir_flag(FLAG_N, true);
                self.definir_flag(FLAG_H, true);
                4
            }
            0x37 => {
                self.definir_flag(FLAG_N, false);
                self.definir_flag(FLAG_H, false);
                self.definir_flag(FLAG_C, true);
                4
            }
            0x3f => {
                let carry = self.flag(FLAG_C);
                self.definir_flag(FLAG_N, false);
                self.definir_flag(FLAG_H, false);
                self.definir_flag(FLAG_C, !carry);
                4
            }
            // RET cc / RET / RETI
            0xc0 | 0xc8 | 0xd0 | 0xd8 => {
                if self.condicao((opcode >> 3) & 0x03) {
                    self.pc = self.desempilhar();
                    20
                } else {
                    8
                }
            }
            0xc9 => {
                self.pc = self.desempilhar();
                16
            }
            0xd9 => {
                self.pc = self.desempilhar();
                self.ime = true;
                self.ei_pendente = false;
                16
            }
            // POP / PUSH (3=AF)
            0xc1 | 0xd1 | 0xe1 | 0xf1 => {
                let valor = self.desempilhar();
                match opcode {
                    0xc1 => self.definir_bc(valor),
                    0xd1 => self.definir_de(valor),
                    0xe1 => self.definir_hl(valor),
                    _ => {
                        self.a = (valor >> 8) as u8;
                        self.f = (valor as u8) & 0xf0;
                    }
                }
                12
            }
            0xc5 | 0xd5 | 0xe5 | 0xf5 => {
                let valor = match opcode {
                    0xc5 => self.bc(),
                    0xd5 => self.de(),
                    0xe5 => self.hl(),
                    _ => ((self.a as u16) << 8) | (self.f & 0xf0) as u16,
                };
                self.empilhar(valor);
                16
            }
            // JP cc / JP / JP HL
            0xc2 | 0xca | 0xd2 | 0xda => {
                let destino = self.buscar_palavra();
                if self.condicao((opcode >> 3) & 0x03) {
                    self.pc = destino;
                    16
                } else {
                    12
                }
            }
            0xc3 => {
                self.pc = self.buscar_palavra();
                16
            }
            0xe9 => {
                self.pc = self.hl();
                4
            }
            // CALL cc / CALL
            0xc4 | 0xcc | 0xd4 | 0xdc => {
                let destino = self.buscar_palavra();
                if self.condicao((opcode >> 3) & 0x03) {
                    let retorno = self.pc;
                    self.empilhar(retorno);
                    self.pc = destino;
                    24
                } else {
                    12
                }
            }
            0xcd => {
                let destino = self.buscar_palavra();
                let retorno = self.pc;
                self.empilhar(retorno);
                self.pc = destino;
                24
            }
            // ALU A,d8
            0xc6 | 0xce | 0xd6 | 0xde | 0xe6 | 0xee | 0xf6 | 0xfe => {
                let valor = self.buscar_byte();
                self.alu((opcode >> 3) & 0x07, valor);
                8
            }
            // RST
            0xc7 | 0xcf | 0xd7 | 0xdf | 0xe7 | 0xef | 0xf7 | 0xff => {
                let retorno = self.pc;
                self.empilhar(retorno);
                self.pc = (opcode & 0x38) as u16;
                16
            }
            0xcb => self.executar_cb(),
            0xe0 => {
                let deslocamento = self.buscar_byte();
                self.escrever(0xff00 + deslocamento as u16, self.a);
                12
            }
            0xf0 => {
                let deslocamento = self.buscar_byte();
                self.a = self.ler(0xff00 + deslocamento as u16);
                12
            }
            0xe2 => {
                let endereco = 0xff00 + self.c as u16;
                self.escrever(endereco, self.a);
                8
            }
            0xf2 => {
                self.a = self.ler(0xff00 + self.c as u16);
                8
            }
            0xea => {
                let endereco = self.buscar_palavra();
                self.escrever(endereco, self.a);
                16
            }
            0xfa => {
                let endereco = self.buscar_palavra();
                self.a = self.ler(endereco);
                16
            }
            0xe8 => {
                let deslocamento = self.buscar_byte() as i8;
                self.sp = self.somar_sp_deslocamento(deslocamento);
                16
            }
            0xf8 => {
                let deslocamento = self.buscar_byte() as i8;
                let resultado = self.somar_sp_deslocamento(deslocamento);
                self.definir_hl(resultado);
                12
            }
            0xf9 => {
                self.sp = self.hl();
                8
            }
            0xf3 => {
                self.ime = false;
                self.ei_pendente = false;
                4
            }
            0xfb => {
                self.ei_pendente = true;
                4
            }
            ilegal => {
                return Err(format!(
                    "opcode SM83 ilegal 0x{ilegal:02X} em 0x{endereco_opcode:04X}"
                ));
            }
        };
        Ok(ciclos)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// ROM falsa de `bancos` bancos de 16 KiB com `codigo` em 0x0100.
    fn simulador_com(codigo: &[u8]) -> Simulador {
        simulador_com_bancos(codigo, 2)
    }

    fn simulador_com_bancos(codigo: &[u8], bancos: usize) -> Simulador {
        let mut rom = vec![0u8; bancos * 16384];
        rom[0x0100..0x0100 + codigo.len()].copy_from_slice(codigo);
        Simulador::novo(rom)
    }

    #[test]
    fn estado_inicial_pos_boot_aproximado() {
        let sim = simulador_com(&[0x00]);
        assert_eq!(sim.pc, 0x0100);
        assert_eq!(sim.sp, 0xfffe);
        assert_eq!(sim.f, 0xb0);
        assert_eq!(sim.ler(0xff40), 0x91);
    }

    #[test]
    fn aritmetica_e_flags() {
        // LD A,0x3A; ADD A,0xC6 -> 0x00 com Z,H,C; ADC A,0x00 -> 0x01
        let mut sim = simulador_com(&[0x3e, 0x3a, 0xc6, 0xc6, 0xce, 0x00]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.a, 0x01);
        assert_eq!(sim.f, 0x00);

        // LD A,0x10; SUB 0x01 -> 0x0F com N,H; CP 0x0F -> Z,N sem mudar A
        let mut sim = simulador_com(&[0x3e, 0x10, 0xd6, 0x01, 0xfe, 0x0f]);
        sim.executar_passos(2).unwrap();
        assert_eq!(sim.a, 0x0f);
        assert_eq!(sim.f, FLAG_N | FLAG_H);
        sim.passo().unwrap();
        assert_eq!(sim.a, 0x0f);
        assert_eq!(sim.f, FLAG_Z | FLAG_N);

        // SBC com carry: LD A,0x00; SCF; SBC A,0x00 -> 0xFF, N,H,C
        let mut sim = simulador_com(&[0x3e, 0x00, 0x37, 0xde, 0x00]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.a, 0xff);
        assert_eq!(sim.f, FLAG_N | FLAG_H | FLAG_C);

        // AND liga H; XOR zera; OR; INC preserva C; DEC com H
        let mut sim = simulador_com(&[
            0x3e, 0xf0, // LD A,0xF0
            0xe6, 0x0f, // AND 0x0F -> 0x00
        ]);
        sim.executar_passos(2).unwrap();
        assert_eq!(sim.f, FLAG_Z | FLAG_H);

        let mut sim = simulador_com(&[0x37, 0x06, 0x0f, 0x04, 0x05]);
        // SCF; LD B,0x0F; INC B -> 0x10 H e C preservado; DEC B -> 0x0F N,H,C
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.b, 0x10);
        assert_eq!(sim.f, FLAG_H | FLAG_C);
        sim.passo().unwrap();
        assert_eq!(sim.b, 0x0f);
        assert_eq!(sim.f, FLAG_N | FLAG_H | FLAG_C);
    }

    #[test]
    fn daa_soma_e_subtracao() {
        // 0x15 + 0x27 = 0x3C -> DAA -> 0x42
        let mut sim = simulador_com(&[0x3e, 0x15, 0xc6, 0x27, 0x27]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.a, 0x42);
        assert_eq!(sim.f & (FLAG_Z | FLAG_H | FLAG_C), 0);

        // 0x42 - 0x27 = 0x1B -> DAA -> 0x15, N continua ligado
        let mut sim = simulador_com(&[0x3e, 0x42, 0xd6, 0x27, 0x27]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.a, 0x15);
        assert_eq!(sim.f, FLAG_N);

        // 0x99 + 0x99 = 0x32 com carry -> DAA -> 0x98 com carry
        let mut sim = simulador_com(&[0x3e, 0x99, 0xc6, 0x99, 0x27]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.a, 0x98);
        assert_eq!(sim.f & FLAG_C, FLAG_C);
    }

    #[test]
    fn prefixo_cb() {
        // LD B,0x80; RLC B -> 0x01 C; BIT 0,B -> Z=0,H=1; RES 0,B; SET 7,B
        let mut sim = simulador_com(&[
            0x06, 0x80, 0xcb, 0x00, 0xcb, 0x40, 0xcb, 0x80, 0xcb, 0xf8,
        ]);
        sim.executar_passos(2).unwrap();
        assert_eq!(sim.b, 0x01);
        assert_eq!(sim.f, FLAG_C);
        sim.passo().unwrap();
        assert_eq!(sim.f, FLAG_H | FLAG_C); // BIT preserva o carry
        sim.executar_passos(2).unwrap();
        assert_eq!(sim.b, 0x80);

        // LD A,0x3C; SWAP A -> 0xC3; SRL A -> 0x61 C; SRA com sinal
        let mut sim = simulador_com(&[0x3e, 0x3c, 0xcb, 0x37, 0xcb, 0x3f]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.a, 0x61);
        assert_eq!(sim.f, FLAG_C);

        let mut sim = simulador_com(&[0x3e, 0x81, 0xcb, 0x2f]);
        sim.executar_passos(2).unwrap();
        assert_eq!(sim.a, 0xc0);
        assert_eq!(sim.f, FLAG_C);

        // BIT em (HL) custa 12, RES em (HL) custa 16
        let mut sim = simulador_com(&[0x21, 0x00, 0xc0, 0xcb, 0x46, 0xcb, 0x86]);
        sim.escrever(0xc000, 0xff);
        sim.passo().unwrap();
        assert_eq!(sim.passo().unwrap(), 12);
        assert_eq!(sim.passo().unwrap(), 16);
        assert_eq!(sim.ler(0xc000), 0xfe);
    }

    #[test]
    fn pilha_chamadas_e_retornos() {
        // LD SP,0xFFFE; CALL sub; LD B,A; laco. Sub: LD A,0x77; RET
        let mut rom = vec![0u8; 32768];
        rom[0x100..0x103].copy_from_slice(&[0x31, 0xfe, 0xff]);
        rom[0x103..0x106].copy_from_slice(&[0xcd, 0x09, 0x01]);
        rom[0x106] = 0x47;
        rom[0x107..0x109].copy_from_slice(&[0x18, 0xfe]);
        rom[0x109..0x10b].copy_from_slice(&[0x3e, 0x77]);
        rom[0x10b] = 0xc9;
        let mut sim = Simulador::novo(rom);
        sim.executar_passos(5).unwrap();
        assert_eq!(sim.b, 0x77);
        assert_eq!(sim.sp, 0xfffe);
        assert_eq!(sim.pc, 0x0107);

        // PUSH/POP AF mascara o nibble baixo de F
        let mut sim = simulador_com(&[0x3e, 0x12, 0xf5, 0x3e, 0x00, 0xf1]);
        sim.f = 0xff;
        sim.executar_passos(4).unwrap();
        assert_eq!(sim.a, 0x12);
        assert_eq!(sim.f, 0xf0);

        // RST 0x18 empilha o retorno e salta para 0x0018
        let mut sim = simulador_com(&[0xdf]);
        assert_eq!(sim.passo().unwrap(), 16);
        assert_eq!(sim.pc, 0x0018);
        assert_eq!(sim.sp, 0xfffc);
    }

    #[test]
    fn ciclos_condicionais_e_saltos() {
        // XOR A (Z=1); JR Z,+2 tomado=12; JR NZ nao tomado=8; JP=16
        let mut sim = simulador_com(&[0xaf, 0x28, 0x02, 0x00, 0x00, 0x20, 0x02, 0xc3, 0x00, 0x01]);
        assert_eq!(sim.passo().unwrap(), 4);
        assert_eq!(sim.passo().unwrap(), 12);
        assert_eq!(sim.pc, 0x0105);
        assert_eq!(sim.passo().unwrap(), 8);
        assert_eq!(sim.passo().unwrap(), 16);
        assert_eq!(sim.pc, 0x0100);
    }

    #[test]
    fn add_sp_e_ld_hl_sp_deslocamento() {
        // LD SP,0x00F8; ADD SP,-8 -> 0x00F0 com H,C; LD HL,SP+8 -> 0x00F8
        let mut sim = simulador_com(&[
            0x31, 0xf8, 0x00, 0xe8, 0xf8, 0xf8, 0x08,
        ]);
        sim.passo().unwrap();
        assert_eq!(sim.passo().unwrap(), 16);
        assert_eq!(sim.sp, 0x00f0);
        assert_eq!(sim.f, FLAG_H | FLAG_C);
        assert_eq!(sim.passo().unwrap(), 12);
        assert_eq!(sim.hl(), 0x00f8);
        assert_eq!(sim.f, 0x00);
    }

    #[test]
    fn mbc5_troca_banco_e_banco_zero_vira_um() {
        let mut rom = vec![0u8; 4 * 16384];
        // Marcadores no inicio de cada banco mapeavel.
        rom[16384] = 0x11;
        rom[2 * 16384] = 0x22;
        rom[3 * 16384] = 0x33;
        // Programa: LD A,2; LD (0x2000),A; LD A,(0x4000); LD B,A;
        //           LD A,0; LD (0x2000),A; LD A,(0x4000); LD C,A
        let codigo = [
            0x3e, 0x02, 0xea, 0x00, 0x20, 0xfa, 0x00, 0x40, 0x47,
            0x3e, 0x00, 0xea, 0x00, 0x20, 0xfa, 0x00, 0x40, 0x4f,
        ];
        rom[0x100..0x100 + codigo.len()].copy_from_slice(&codigo);
        let mut sim = Simulador::novo(rom);
        sim.executar_passos(8).unwrap();
        assert_eq!(sim.b, 0x22);
        assert_eq!(sim.c, 0x11); // banco 0 no 4000-7FFF vira banco 1

        // Bit alto do banco via 3000-3FFF, pela API de memoria.
        sim.escrever(0x2000, 0x03);
        assert_eq!(sim.ler(0x4000), 0x33);
        sim.escrever(0x3000, 0x01);
        sim.escrever(0x2000, 0x02);
        // Banco 0x102 nao existe numa ROM de 4 bancos: gira modulo 4
        // e cai no banco 2.
        assert_eq!(sim.ler(0x4000), 0x22);
    }

    #[test]
    fn bancos_vram_wram_e_espelho() {
        let mut sim = simulador_com(&[0x00]);
        sim.escrever(0xff4f, 0x01);
        sim.escrever(0x8000, 0xaa);
        sim.escrever(0xff4f, 0x00);
        sim.escrever(0x8000, 0xbb);
        assert_eq!(sim.ler(0x8000), 0xbb);
        sim.escrever(0xff4f, 0x01);
        assert_eq!(sim.ler(0x8000), 0xaa);
        assert_eq!(sim.ler(0xff4f) & 0x01, 0x01);

        sim.escrever(0xff70, 0x03);
        sim.escrever(0xd000, 0x33);
        sim.escrever(0xff70, 0x02);
        sim.escrever(0xd000, 0x22);
        assert_eq!(sim.ler(0xd000), 0x22);
        sim.escrever(0xff70, 0x03);
        assert_eq!(sim.ler(0xd000), 0x33);
        // Banco 0 de WRAM vira 1.
        sim.escrever(0xff70, 0x00);
        assert_eq!(sim.ler(0xff70) & 0x07, 0x01);

        // Espelho E000-FDFF de C000-DDFF e RAM externa com banco.
        sim.escrever(0xc123, 0x5a);
        assert_eq!(sim.ler(0xe123), 0x5a);
        sim.escrever(0x0000, 0x0a); // enable da RAM externa
        sim.escrever(0x4000, 0x01);
        sim.escrever(0xa000, 0x66);
        sim.escrever(0x4000, 0x00);
        assert_eq!(sim.ler(0xa000), 0x00);
        sim.escrever(0x4000, 0x01);
        assert_eq!(sim.ler(0xa000), 0x66);
    }

    #[test]
    fn ly_avanca_e_vblank_interrompe() {
        let mut rom = vec![0u8; 32768];
        // Vetor de VBlank em 0x0040: LD A,0x99; LD (0xC000),A; RETI
        rom[0x40..0x46].copy_from_slice(&[0x3e, 0x99, 0xea, 0x00, 0xc0, 0xd9]);
        // Programa: LD A,1; LD (0xFFFF),A; EI; HALT; JR -3 (volta ao HALT)
        let codigo = [0x3e, 0x01, 0xea, 0xff, 0xff, 0xfb, 0x76, 0x18, 0xfd];
        rom[0x100..0x100 + codigo.len()].copy_from_slice(&codigo);
        let mut sim = Simulador::novo(rom);
        // HALT espera em passos de 4 ciclos ate LY=144 (144*456 ciclos).
        sim.executar_passos(20000).unwrap();
        assert_eq!(sim.ler(0xc000), 0x99);
        assert!(sim.ciclos >= 144 * 456);
        assert!(sim.ly >= PRIMEIRA_LINHA_VBLANK || sim.ciclos > 154 * 456);
    }

    #[test]
    fn ei_tem_atraso_de_uma_instrucao() {
        let mut rom = vec![0u8; 32768];
        rom[0x40] = 0xd9; // RETI no vetor de VBlank
        rom[0x100..0x103].copy_from_slice(&[0xfb, 0x00, 0x00]); // EI; NOP; NOP
        let mut sim = Simulador::novo(rom);
        sim.escrever(0xffff, 0x01); // IE: VBlank
        sim.escrever(0xff0f, 0x01); // IF: VBlank pendente
        sim.passo().unwrap(); // EI
        assert_eq!(sim.pc, 0x0101);
        sim.passo().unwrap(); // NOP (IME liga depois dele)
        assert_eq!(sim.pc, 0x0102);
        let ciclos = sim.passo().unwrap(); // agora dispara
        assert_eq!(ciclos, 20);
        assert_eq!(sim.pc, 0x0040);
        assert_eq!(sim.ler(0xff0f) & 0x01, 0x00);
    }

    #[test]
    fn joypad_respeita_selecao() {
        let mut sim = simulador_com(&[0x00]);
        sim.definir_joypad(0b1000_1001); // Baixo + Start + A
        sim.escrever(0xff00, 0x10); // P15 baixo: botoes
        assert_eq!(sim.ler(0xff00), 0xd6); // A e Start ativos (baixo)
        sim.escrever(0xff00, 0x20); // P14 baixo: direcoes
        assert_eq!(sim.ler(0xff00), 0xe7); // Baixo ativo (bit3 baixo)
        sim.escrever(0xff00, 0x30); // nada selecionado
        assert_eq!(sim.ler(0xff00), 0xff);
    }

    #[test]
    fn paletas_com_auto_incremento_e_key1_stop() {
        let mut sim = simulador_com(&[0x00]);
        sim.escrever(0xff68, 0x80); // BCPS indice 0 com auto-incremento
        sim.escrever(0xff69, 0x1f);
        sim.escrever(0xff69, 0x03);
        assert_eq!(sim.ler(0xff68), 0x82);
        sim.escrever(0xff68, 0x00);
        assert_eq!(sim.ler(0xff69), 0x1f);
        sim.escrever(0xff68, 0x01);
        assert_eq!(sim.ler(0xff69), 0x03);

        // LD A,1; LDH (0x4D),A; STOP -> velocidade dupla ligada
        let mut sim = simulador_com(&[0x3e, 0x01, 0xe0, 0x4d, 0x10, 0x00, 0x00]);
        sim.executar_passos(3).unwrap();
        assert_eq!(sim.ler(0xff4d) & 0x81, 0x80);
        assert_eq!(sim.pc, 0x0106);
    }

    #[test]
    fn div_e_stat_lyc() {
        // 64 NOPs = 256 ciclos -> DIV=1
        let mut sim = simulador_com(&[0x00; 64]);
        sim.executar_passos(64).unwrap();
        assert_eq!(sim.ler(0xff04), 1);
        sim.escrever(0xff04, 0x55); // escrever zera o DIV
        assert_eq!(sim.ler(0xff04), 0);

        // Coincidencia LYC com interrupcao STAT habilitada (bit6).
        let mut sim = simulador_com(&[0x00]);
        sim.escrever(0xff45, 0x00); // LYC=0, LY comeca em 0
        sim.escrever(0xff41, 0x40);
        assert_eq!(sim.ler(0xff41) & 0x04, 0x04);
        assert_eq!(sim.ler(0xff0f) & 0x02, 0x02);
    }

    #[test]
    fn opcode_ilegal_e_erro() {
        for ilegal in [0xd3u8, 0xdb, 0xdd, 0xe3, 0xe4, 0xeb, 0xec, 0xed, 0xf4, 0xfc, 0xfd] {
            let mut sim = simulador_com(&[ilegal]);
            assert!(sim.passo().is_err(), "opcode 0x{ilegal:02X} devia ser ilegal");
        }
    }

    #[test]
    fn halt_acorda_com_ime_desligado() {
        // HALT; LD A,0x42 — com IE/IF pendentes e IME=0, acorda e segue.
        let mut sim = simulador_com(&[0x76, 0x3e, 0x42]);
        sim.escrever(0xffff, 0x01);
        sim.executar_passos(2).unwrap(); // entra em HALT e espera
        sim.escrever(0xff0f, 0x01);
        sim.executar_passos(1).unwrap();
        assert_eq!(sim.a, 0x42);
    }

    #[test]
    fn vram_e_paletas_bloqueadas_no_modo_3() {
        let mut sim = simulador_com(&[0x00]);
        // LY=0, ciclos 0: modo 2, VRAM acessivel.
        sim.escrever(0x8000, 0x42);
        sim.escrever(0xff68, 0x80);
        sim.escrever(0xff69, 0x1f);
        // Entra no modo 3 (80..252 ciclos da linha).
        sim.avancar_tempo(100);
        assert_eq!(sim.ler(0xff41) & 0x03, 3);
        assert_eq!(sim.ler(0x8000), 0xff);
        sim.escrever(0x8000, 0x99); // ignorada
        sim.escrever(0xff68, 0x00);
        assert_eq!(sim.ler(0xff69), 0xff);
        sim.escrever(0xff69, 0x77); // ignorada, sem auto-incremento
        // VBlank libera: valores originais intactos.
        sim.avancar_tempo(144 * 456);
        assert_eq!(sim.ler(0x8000), 0x42);
        sim.escrever(0xff68, 0x00);
        assert_eq!(sim.ler(0xff69), 0x1f);
        // LCD desligada libera mesmo no inicio da linha.
        sim.escrever(0xff40, 0x00);
        sim.escrever(0x8000, 0x55);
        assert_eq!(sim.ler(0x8000), 0x55);
    }

    #[test]
    fn oam_bloqueada_nos_modos_2_e_3() {
        let mut sim = simulador_com(&[0x00]);
        // Modo 2 logo no inicio: escrita ignorada, leitura 0xFF.
        assert_eq!(sim.ler(0xff41) & 0x03, 2);
        sim.escrever(0xfe00, 0x42);
        assert_eq!(sim.ler(0xfe00), 0xff);
        // HBlank (modo 0) libera.
        sim.avancar_tempo(300);
        assert_eq!(sim.ler(0xff41) & 0x03, 0);
        sim.escrever(0xfe00, 0x42);
        assert_eq!(sim.ler(0xfe00), 0x42);
        // Modo 3 da linha seguinte bloqueia de novo.
        sim.avancar_tempo(456 - 300 + 100);
        assert_eq!(sim.ler(0xff41) & 0x03, 3);
        assert_eq!(sim.ler(0xfe00), 0xff);
        sim.escrever(0xfe00, 0x99);
        sim.avancar_tempo(144 * 456);
        assert_eq!(sim.ler(0xfe00), 0x42);
    }

    #[test]
    fn hdma_hblank_transfere_um_bloco_por_hblank() {
        let mut sim = simulador_com(&[0x00]);
        for i in 0..32u16 {
            sim.escrever(0xc000 + i, i as u8);
        }
        sim.escrever(0xff51, 0xc0);
        sim.escrever(0xff52, 0x00);
        sim.escrever(0xff53, 0x18); // destino 0x9800
        sim.escrever(0xff54, 0x00);
        sim.escrever(0xff55, 0x81); // HBlank, 2 blocos
        assert_eq!(sim.ler(0xff55), 1); // 2-1 blocos restantes
        // Nada transferido ainda.
        sim.escrever(0xff40, 0x00);
        assert_eq!(sim.ler(0x9800), 0x00);
        sim.escrever(0xff40, 0x91);
        // Um HBlank: primeiro bloco chega, segundo nao.
        sim.avancar_tempo(456);
        assert_eq!(sim.ler(0xff55), 0);
        sim.avancar_tempo(456);
        assert_eq!(sim.ler(0xff55), 0xff); // terminou
        sim.avancar_tempo(144 * 456);
        for i in 0..32u16 {
            assert_eq!(sim.ler(0x9800 + i), i as u8);
        }
    }

    #[test]
    fn hdma_hblank_pode_ser_cancelado() {
        let mut sim = simulador_com(&[0x00]);
        sim.escrever(0xff51, 0xc0);
        sim.escrever(0xff52, 0x00);
        sim.escrever(0xff53, 0x18);
        sim.escrever(0xff54, 0x00);
        sim.escrever(0xff55, 0x87); // HBlank, 8 blocos
        assert_eq!(sim.ler(0xff55), 7);
        sim.escrever(0xff55, 0x00); // bit7=0 cancela
        assert_eq!(sim.ler(0xff55), 0xff);
        sim.avancar_tempo(10 * 456);
        assert_eq!(sim.ler(0xff55), 0xff);
    }

    #[test]
    fn gdma_transfere_na_hora_consumindo_ciclos() {
        let mut sim = simulador_com(&[0x00]);
        for i in 0..48u16 {
            sim.escrever(0xc000 + i, 0xa0 + i as u8);
        }
        sim.escrever(0xff51, 0xc0);
        sim.escrever(0xff52, 0x00);
        sim.escrever(0xff53, 0x18);
        sim.escrever(0xff54, 0x00);
        let antes = sim.ciclos;
        sim.escrever(0xff55, 0x02); // GDMA, 3 blocos
        assert_eq!(sim.ciclos - antes, 24); // 8 ciclos por bloco
        assert_eq!(sim.ler(0xff55), 0xff);
        sim.avancar_tempo(144 * 456);
        for i in 0..48u16 {
            assert_eq!(sim.ler(0x9800 + i), 0xa0 + i as u8);
        }
    }

    #[test]
    fn ram_externa_so_com_enable_e_bancos() {
        let mut sim = simulador_com(&[0x00]);
        // Sem enable: leitura 0xFF, escrita ignorada.
        assert_eq!(sim.ler(0xa000), 0xff);
        sim.escrever(0xa000, 0x42);
        sim.escrever(0x0000, 0x0a);
        assert_eq!(sim.ler(0xa000), 0x00);
        sim.escrever(0xa000, 0x42);
        assert_eq!(sim.ler(0xa000), 0x42);
        // Bancos 0..3 distintos; valor maior gira nos 2 bits baixos.
        sim.escrever(0x4000, 0x03);
        assert_eq!(sim.ler(0xa000), 0x00);
        sim.escrever(0xa000, 0x33);
        sim.escrever(0x4000, 0x04); // vira banco 0
        assert_eq!(sim.ler(0xa000), 0x42);
        sim.escrever(0x4000, 0xff); // vira banco 3
        assert_eq!(sim.ler(0xa000), 0x33);
        // Desligar o enable esconde a RAM de novo.
        sim.escrever(0x0000, 0x00);
        assert_eq!(sim.ler(0xa000), 0xff);
        sim.escrever(0xa000, 0x99);
        sim.escrever(0x1fff, 0x1a); // nibble baixo 0x0A tambem liga
        assert_eq!(sim.ler(0xa000), 0x33);
    }
}
