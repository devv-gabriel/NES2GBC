// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Testes de ponta a ponta: ROM de NES sintetico -> .gbc gerado ->
//! execucao no simulador SM83 -> conferencia da memoria.

use sm83::Simulador;

fn montar_rom_nes(programa: &[(u16, &[u8])], nmi: u16, reset: u16, chr: Option<Vec<u8>>) -> Vec<u8> {
    let mut prg = vec![0u8; 32 * 1024];
    for (endereco, bytes) in programa {
        let inicio = (*endereco as usize) & 0x7fff;
        prg[inicio..inicio + bytes.len()].copy_from_slice(bytes);
    }
    let base = prg.len() - 6;
    prg[base..base + 2].copy_from_slice(&nmi.to_le_bytes());
    prg[base + 2..base + 4].copy_from_slice(&reset.to_le_bytes());
    prg[base + 4..base + 6].copy_from_slice(&nmi.to_le_bytes());
    let chr = chr.unwrap_or_else(|| vec![0u8; 8 * 1024]);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"NES\x1a");
    bytes.push(2);
    bytes.push((chr.len() / (8 * 1024)) as u8);
    bytes.extend_from_slice(&[0; 10]);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&chr);
    bytes
}

fn gerar_e_simular(rom_nes: &[u8], passos: usize) -> Simulador {
    let rom = ines::analisar(rom_nes).unwrap();
    let descoberta = descobrir::descobrir(&rom).unwrap();
    let resultado = gerar::gerar(&rom, &descoberta).unwrap();
    assert_eq!(&resultado.rom_gbc[0x0134..0x013b], b"NES2GBC");
    assert_eq!(resultado.rom_gbc[0x0147], 0x1a); // MBC5 + RAM, sem bateria
    let mut simulador = Simulador::novo(resultado.rom_gbc);
    simulador.executar_passos(passos).unwrap();
    simulador
}

#[test]
fn programa_com_subrotina_e_espera_vblank_roda() {
    // RESET: SEI, CLD, pilha, desliga PPU, JSR sub, laco BIT $2002/BPL
    // incrementando $10 a cada quadro. Sub grava $42 em $10.
    let rom = montar_rom_nes(
        &[
            (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xa9, 0x00, 0x8d, 0x00, 0x20]),
            (0xc00a, &[0x20, 0x20, 0xc0]),       // JSR $C020
            (0xc00d, &[0x2c, 0x02, 0x20]),       // BIT $2002
            (0xc010, &[0x10, 0xfb]),             // BPL $C00D
            (0xc012, &[0xe6, 0x10]),             // INC $10
            (0xc014, &[0x4c, 0x0d, 0xc0]),       // JMP $C00D
            (0xc020, &[0xa9, 0x42, 0x85, 0x10, 0x60]), // LDA #$42; STA $10; RTS
            (0xc030, &[0x40]),                   // RTI
        ],
        0xc030,
        0xc000,
        None,
    );
    let simulador = gerar_e_simular(&rom, 1_200_000);
    // $10 comecou em $42 e incrementou em quadros seguintes.
    assert!(simulador.ler(0xc010) > 0x42, "contador = {:#x}", simulador.ler(0xc010));
}

#[test]
fn opcodes_aritmetica_pilha_e_indiretos() {
    let programa: &[(u16, &[u8])] = &[
        // CLC; LDA #$50; ADC #$50 -> A=$A0, V=1, N=1, C=0
        (0xc000, &[0x18, 0xa9, 0x50, 0x69, 0x50, 0x85, 0x20, 0x08, 0x68, 0x85, 0x21]),
        // SEC; LDA #$00; SBC #$01 -> A=$FF, C=0, N=1
        (0xc00b, &[0x38, 0xa9, 0x00, 0xe9, 0x01, 0x85, 0x22, 0x08, 0x68, 0x85, 0x23]),
        // LDA #$0F; ASL A -> $1E; ROL A -> $3C (carry 0)
        (0xc016, &[0xa9, 0x0f, 0x0a, 0x85, 0x24, 0x2a, 0x85, 0x25]),
        // Ponteiro $30 -> $C100; LDX #3; LDA $C100,X -> $40
        (0xc01e, &[0xa9, 0x00, 0x85, 0x30, 0xa9, 0xc1, 0x85, 0x31]),
        (0xc026, &[0xa2, 0x03, 0xbd, 0x00, 0xc1, 0x85, 0x26]),
        // LDY #2; LDA ($30),Y -> $30
        (0xc02d, &[0xa0, 0x02, 0xb1, 0x30, 0x85, 0x27]),
        // Ponteiro $32 -> $C080; JMP ($0032)
        (0xc033, &[0xa9, 0x80, 0x85, 0x32, 0xa9, 0xc0, 0x85, 0x33, 0x6c, 0x32, 0x00]),
        (0xc080, &[0xa9, 0x77, 0x85, 0x28, 0x4c, 0x84, 0xc0]), // LDA #$77; STA $28; JMP $C084
        (0xc100, &[0x10, 0x20, 0x30, 0x40]),
        (0xc110, &[0x40]), // RTI (NMI/IRQ)
    ];
    // O alvo do JMP indireto entra pela descoberta como vetor, como um
    // trace/dica faria num jogo real; sem isso ele nao seria traduzido.
    let rom = montar_rom_nes(programa, 0xc080, 0xc000, None);
    let simulador = gerar_e_simular(&rom, 1_000_000);
    assert_eq!(simulador.ler(0xc020), 0xa0, "ADC resultado");
    assert_eq!(simulador.ler(0xc021) & 0xc1, 0xc0, "ADC flags N+V, sem C");
    assert_eq!(simulador.ler(0xc022), 0xff, "SBC resultado");
    assert_eq!(simulador.ler(0xc023) & 0x81, 0x80, "SBC flags N, sem C");
    assert_eq!(simulador.ler(0xc024), 0x1e, "ASL");
    assert_eq!(simulador.ler(0xc025), 0x3c, "ROL");
    assert_eq!(simulador.ler(0xc026), 0x40, "abs,X");
    assert_eq!(simulador.ler(0xc027), 0x30, "(zp),Y ptr={:02x}{:02x} y={:02x} a={:02x} p={:02x} pc={:04x}", simulador.ler(0xc031), simulador.ler(0xc030), simulador.d, simulador.b, simulador.e, simulador.pc);
    assert_eq!(simulador.ler(0xc028), 0x77, "JMP indireto");
}

#[test]
fn video_paleta_nametable_e_oam() {
    // Escreve paleta, um tile na nametable, atributo, sprite via DMA,
    // liga NMI+renderizacao e fica em laco; o NMI incrementa $11.
    let programa: &[(u16, &[u8])] = &[
        (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
        // $2006 = $3F00; $2007 = $0F, $16 (fundo e cor 1)
        (0xc005, &[0xa9, 0x3f, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20]),
        (0xc00f, &[0xa9, 0x0f, 0x8d, 0x07, 0x20, 0xa9, 0x16, 0x8d, 0x07, 0x20]),
        // $2006 = $2146 (tile 6,10; cena estatica, corte centrado
        // Y0=6 da etapa 15: linha 4 do mapa do GBC); $2007 = $24
        (0xc019, &[0xa9, 0x21, 0x8d, 0x06, 0x20, 0xa9, 0x46, 0x8d, 0x06, 0x20]),
        (0xc023, &[0xa9, 0x24, 0x8d, 0x07, 0x20]),
        // $2006 = $23D1; $2007 = atributo $40 (paleta 1 no quadrante do tile 6,10)
        (0xc028, &[0xa9, 0x23, 0x8d, 0x06, 0x20, 0xa9, 0xd1, 0x8d, 0x06, 0x20]),
        (0xc032, &[0xa9, 0x40, 0x8d, 0x07, 0x20]),
        // Sprite 0 em $0200: Y=100, tile=5, attr=0, X=78; DMA $4014=2
        // (dentro do corte; sprite acima do corte e descartado na
        // selecao dos 40 visiveis)
        (0xc037, &[0xa9, 100, 0x8d, 0x00, 0x02, 0xa9, 5, 0x8d, 0x01, 0x02]),
        (0xc041, &[0xa9, 0x00, 0x8d, 0x02, 0x02, 0xa9, 78, 0x8d, 0x03, 0x02]),
        (0xc04b, &[0xa9, 0x02, 0x8d, 0x14, 0x40]),
        // Rolagem zero (loopy: $2006 mexeu em t), ctrl NMI, mascara BG+sprites
        (0xc050, &[0xa9, 0x00, 0x8d, 0x05, 0x20, 0x8d, 0x05, 0x20]),
        (0xc058, &[0xa9, 0x80, 0x8d, 0x00, 0x20, 0xa9, 0x1e, 0x8d, 0x01, 0x20]),
        (0xc062, &[0x4c, 0x62, 0xc0]), // JMP $C062
        (0xc068, &[0xe6, 0x11, 0x40]), // NMI: INC $11; RTI
    ];
    let mut chr = vec![0u8; 8 * 1024];
    // Tile $24 da pattern table 0: primeira linha toda cor 1 (plano 0).
    chr[0x24 * 16] = 0xff;
    let rom = montar_rom_nes(programa, 0xc068, 0xc000, Some(chr));
    let mut simulador = gerar_e_simular(&rom, 3_000_000);
    assert!(simulador.ler(0xc011) > 0, "NMI nao rodou");
    // VRAM so e legivel fora do modo 3: espera o VBlank. A
    // apresentacao e assincrona (GDMA/paletas/OAM na interrupcao de
    // VBlank), entao avanca um pouco alem do inicio do VBlank.
    for _ in 0..200_000 {
        if simulador.ler(0xff44) >= 144 {
            break;
        }
        simulador.passo().unwrap();
    }
    for _ in 0..2_000 {
        simulador.passo().unwrap();
    }
    assert_eq!(simulador.ler(0x9880), 0x24, "tile no mapa do GBC");
    // Atributo no banco 1 da VRAM: paleta 1.
    simulador.escrever(0xff4f, 1);
    assert_eq!(simulador.ler(0x9880) & 0x07, 1, "atributo/paleta");
    simulador.escrever(0xff4f, 0);
    // Tile convertido: linha 0 = plano0 $FF, plano1 $00.
    assert_eq!(simulador.ler(0x8000 + 0x24 * 16), 0xff);
    assert_eq!(simulador.ler(0x8000 + 0x24 * 16 + 1), 0x00);
    // OAM convertida com corte centrado (etapa 15): Y=100-31,
    // X=78-40, tile=5. Leitura de OAM so e
    // valida fora dos modos 2/3: avanca ate o VBlank, como no hardware.
    for _ in 0..200_000 {
        if simulador.ler(0xff44) >= 144 {
            break;
        }
        simulador.passo().unwrap();
    }
    for _ in 0..2_000 {
        simulador.passo().unwrap();
    }
    assert_eq!(simulador.ler(0xfe00), 69);
    assert_eq!(simulador.ler(0xfe01), 38);
    assert_eq!(simulador.ler(0xfe02), 5);
    // LCDC com BG e sprites ligados.
    assert_eq!(simulador.ler(0xff40) & 0x83, 0x83);
}

#[test]
fn codigo_grande_usa_varios_bancos_e_despachante() {
    // Programa com mais de 3276 instrucoes e codigo traduzido maior que
    // um banco: exercita trampolins, tabela do despachante em mais de
    // um banco e retorno de sub-rotina pelo despachante.
    let mut programa = vec![0x78, 0xd8, 0xa2, 0xff, 0x9a]; // SEI CLD LDX #$FF TXS
    // JSR $F000 (sub-rotina depois do preenchimento)
    programa.extend_from_slice(&[0x20, 0x00, 0xf0]);
    for _ in 0..5000 {
        programa.extend_from_slice(&[0xe6, 0x10]); // INC $10
    }
    programa.extend_from_slice(&[0xa5, 0x10, 0x85, 0x11]); // LDA $10; STA $11
    let laco = 0xc000u16 + programa.len() as u16;
    programa.extend_from_slice(&[0x4c, laco as u8, (laco >> 8) as u8]); // JMP laco
    let rom = montar_rom_nes(
        &[
            (0xc000, &programa),
            (0xf000, &[0xa9, 0x07, 0x85, 0x12, 0x60]), // LDA #7; STA $12; RTS
            (0xf100, &[0x40]),
        ],
        0xf100,
        0xc000,
        None,
    );
    let rom_analisada = ines::analisar(&rom).unwrap();
    let descoberta = descobrir::descobrir(&rom_analisada).unwrap();
    let resultado = gerar::gerar(&rom_analisada, &descoberta).unwrap();
    assert!(
        resultado.tamanho_codigo > 16 * 1024,
        "codigo traduzido deveria passar de um banco: {}",
        resultado.tamanho_codigo
    );
    assert!(resultado.relatorio.contains("banco(s) de codigo"));
    let mut simulador = Simulador::novo(resultado.rom_gbc);
    simulador.executar_passos(8_000_000).unwrap();
    assert_eq!(simulador.ler(0xc012), 7, "sub-rotina nao rodou");
    assert_eq!(
        simulador.ler(0xc011),
        (5000 % 256) as u8,
        "INC $10 x5000 nao completou entre bancos"
    );
}

struct MemoriaDiferencial {
    ram: [u8; 2048],
    prg: Vec<u8>,
}

impl ir::Memoria for MemoriaDiferencial {
    fn ler(&mut self, endereco: u16) -> u8 {
        if endereco < 0x2000 {
            self.ram[(endereco & 0x07ff) as usize]
        } else if endereco >= 0x8000 {
            self.prg[(endereco & 0x7fff) as usize]
        } else {
            0
        }
    }
    fn escrever(&mut self, endereco: u16, valor: u8) {
        if endereco < 0x2000 {
            self.ram[(endereco & 0x07ff) as usize] = valor;
        }
    }
}

#[test]
fn diferencial_interpretador_contra_codigo_traduzido() {
    // Precisao nao negociavel: um programa pseudo-aleatorio deterministico
    // com centenas de opcodes/modos roda no interpretador de referencia da
    // IR e no codigo SM83 traduzido; estado final e RAM inteira tem que
    // ser identicos, byte a byte, incluindo flags.
    let mut semente = 0x1234_5678u32;
    let mut aleatorio = move || {
        semente = semente.wrapping_mul(1664525).wrapping_add(1013904223);
        (semente >> 24) as u8
    };
    let mut programa = vec![0x78, 0xd8, 0xa2, 0xff, 0x9a]; // SEI CLD LDX #$FF TXS
    for _ in 0..900 {
        let escolha = aleatorio() % 28;
        let valor = aleatorio();
        let zp = 0x10 + (aleatorio() % 0xe0);
        match escolha {
            0 => programa.extend_from_slice(&[0xa9, valor]),       // LDA #
            1 => programa.extend_from_slice(&[0xa2, valor]),       // LDX #
            2 => programa.extend_from_slice(&[0xa0, valor]),       // LDY #
            3 => programa.extend_from_slice(&[0x69, valor]),       // ADC #
            4 => programa.extend_from_slice(&[0xe9, valor]),       // SBC #
            5 => programa.extend_from_slice(&[0x29, valor]),       // AND #
            6 => programa.extend_from_slice(&[0x09, valor]),       // ORA #
            7 => programa.extend_from_slice(&[0x49, valor]),       // EOR #
            8 => programa.extend_from_slice(&[0xc9, valor]),       // CMP #
            9 => programa.extend_from_slice(&[0xe0, valor]),       // CPX #
            10 => programa.extend_from_slice(&[0xc0, valor]),      // CPY #
            11 => programa.extend_from_slice(&[0x85, zp]),         // STA zp
            12 => programa.extend_from_slice(&[0xa5, zp]),         // LDA zp
            13 => programa.extend_from_slice(&[0x95, zp]),         // STA zp,X
            14 => programa.extend_from_slice(&[0xb5, zp]),         // LDA zp,X
            15 => programa.extend_from_slice(&[0x8d, valor, 0x03]), // STA $03xx
            16 => programa.extend_from_slice(&[0xad, valor, 0x03]), // LDA $03xx
            17 => programa.extend_from_slice(&[0xbd, 0x00, 0x04]), // LDA $0400,X
            18 => programa.extend_from_slice(&[0xe6, zp]),         // INC zp
            19 => programa.extend_from_slice(&[0xc6, zp]),         // DEC zp
            20 => programa.extend_from_slice(&[0x06, zp]),         // ASL zp
            21 => programa.extend_from_slice(&[0x46, zp]),         // LSR zp
            22 => programa.extend_from_slice(&[0x26, zp]),         // ROL zp
            23 => programa.extend_from_slice(&[0x66, zp]),         // ROR zp
            24 => programa.push([0x0a, 0x4a, 0x2a, 0x6a][(valor % 4) as usize]), // shift A
            25 => programa.push([0xe8, 0xca, 0xc8, 0x88][(valor % 4) as usize]), // INX DEX INY DEY
            26 => programa.push([0xaa, 0xa8, 0x8a, 0x98, 0xba][(valor % 5) as usize]), // transferencias
            _ => programa.push([0x18, 0x38, 0xb8, 0x48, 0x68, 0x08, 0x28, 0xea]
                [(valor % 8) as usize]), // flags/pilha/NOP
        }
    }
    // BIT pagina zero e comparacoes de memoria no fim.
    programa.extend_from_slice(&[0x24, 0x10, 0xc5, 0x11, 0xe4, 0x12, 0xc4, 0x13]);
    let laco = 0xc000u16 + programa.len() as u16;
    programa.extend_from_slice(&[0x4c, laco as u8, (laco >> 8) as u8]);
    let rom = montar_rom_nes(
        &[(0xc000, &programa), (0xf100, &[0x40])],
        0xf100,
        0xc000,
        None,
    );

    // Referencia: interpretador da IR.
    let rom_analisada = ines::analisar(&rom).unwrap();
    let descoberta = descobrir::descobrir(&rom_analisada).unwrap();
    let instrucoes = ir::baixar(&descoberta);
    let mut memoria = MemoriaDiferencial {
        ram: [0; 2048],
        prg: rom_analisada.prg.clone(),
    };
    let mut estado = ir::Estado::novo(0xc000);
    for _ in 0..100_000 {
        if estado.pc == laco {
            break;
        }
        let instrucao = instrucoes
            .iter()
            .find(|i| i.local.endereco == estado.pc)
            .expect("pc fora das instrucoes descobertas");
        ir::executar(instrucao, &mut estado, &mut memoria);
    }
    assert_eq!(estado.pc, laco);

    // Traduzido: simulador SM83.
    let resultado = gerar::gerar(&rom_analisada, &descoberta).unwrap();
    let mut simulador = Simulador::novo(resultado.rom_gbc);
    simulador.executar_passos(3_000_000).unwrap();
    // Estado residente (0.5.4): B=A, C=X, D=Y, E=P no SM83; S na HRAM.
    // E o estado final exato, so mudou onde ele mora.
    assert_eq!(simulador.b, estado.a, "A diverge");
    assert_eq!(simulador.c, estado.x, "X diverge");
    assert_eq!(simulador.d, estado.y, "Y diverge");
    assert_eq!(simulador.ler(0xff85), estado.s, "S diverge");
    assert_eq!(simulador.e, estado.p, "P (flags) diverge");
    for endereco in 0..2048u16 {
        assert_eq!(
            simulador.ler(0xc000 + endereco),
            memoria.ram[endereco as usize],
            "RAM diverge em {:#06x}",
            endereco
        );
    }
}

#[test]
fn split_de_rolagem_muda_scx_no_meio_do_quadro() {
    // Espera VBlank, zera a rolagem, gasta tempo e muda X para 40 no
    // meio do quadro visivel: o SCX do GBC tem que acompanhar na hora.
    let programa: &[(u16, &[u8])] = &[
        (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
        (0xc005, &[0xa9, 0x0a, 0x8d, 0x01, 0x20]), // mascara: BG ligado
        (0xc00a, &[0x2c, 0x02, 0x20, 0x10, 0xfb]), // espera VBlank
        (0xc00f, &[0xa9, 0x00, 0x8d, 0x05, 0x20, 0x8d, 0x05, 0x20]), // scroll 0,0
        (0xc017, &[0xa2, 0xff]),                   // LDX #$FF
        (0xc019, &[0xca, 0xd0, 0xfd]),             // DEX; BNE
        (0xc01c, &[0xa9, 0x28, 0x8d, 0x05, 0x20, 0xa9, 0x00, 0x8d, 0x05, 0x20]),
        (0xc026, &[0x4c, 0x0a, 0xc0]),
        (0xc030, &[0x40]),
    ];
    let rom = montar_rom_nes(programa, 0xc030, 0xc000, None);
    let rom_analisada = ines::analisar(&rom).unwrap();
    let descoberta = descobrir::descobrir(&rom_analisada).unwrap();
    let resultado = gerar::gerar(&rom_analisada, &descoberta).unwrap();
    let mut simulador = Simulador::novo(resultado.rom_gbc);
    let mut viu_split = false;
    for _ in 0..4000 {
        simulador.executar_passos(1_000).unwrap();
        if simulador.ler(0xff43) == 40 {
            viu_split = true;
            break;
        }
    }
    assert!(viu_split, "SCX nunca virou 40; ultimo = {}", simulador.ler(0xff43));
}

#[test]
fn espera_sprite0_e_sprite_escondido_nao_gera_hit() {
    // Padrao classico de HUD fixo: esperar o hit do sprite 0 limpar e
    // depois setar (BIT $2002 / BVS / BVC). Com sprite 0 em Y=20 o
    // laco tem que completar a cada quadro e incrementar $10.
    let montar = |y_sprite0: u8| {
        montar_rom_nes(
            &[
                (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
                // Sprite 0 em $0200: Y, tile=5, attr=0, X=30; DMA $4014=2
                (0xc005, &[0xa9, y_sprite0, 0x8d, 0x00, 0x02, 0xa9, 5, 0x8d, 0x01, 0x02]),
                (0xc00f, &[0xa9, 0x00, 0x8d, 0x02, 0x02, 0xa9, 30, 0x8d, 0x03, 0x02]),
                (0xc019, &[0xa9, 0x02, 0x8d, 0x14, 0x40]),
                // Mascara: BG + sprites ligados
                (0xc01e, &[0xa9, 0x1e, 0x8d, 0x01, 0x20]),
                (0xc023, &[0x2c, 0x02, 0x20, 0x70, 0xfb]), // espera hit limpar
                (0xc028, &[0x2c, 0x02, 0x20, 0x50, 0xfb]), // espera hit setar
                (0xc02d, &[0xe6, 0x10]),                   // INC $10
                (0xc02f, &[0x4c, 0x23, 0xc0]),             // JMP $C023
                (0xc040, &[0x40]),
            ],
            0xc040,
            0xc000,
            None,
        )
    };
    let simulador = gerar_e_simular(&montar(20), 4_000_000);
    assert!(
        simulador.ler(0xc010) > 0,
        "laco de espera do sprite 0 nunca completou"
    );
    // Sprite 0 escondido (Y=$FF, fora da tela): nenhum hit pode ser
    // gerado, senao um jogo que so espera o hit limpar sai do laco na
    // hora errada e um que espera setar avanca sem split nenhum.
    let simulador = gerar_e_simular(&montar(0xff), 4_000_000);
    assert_eq!(
        simulador.ler(0xc010),
        0,
        "sprite 0 escondido gerou hit falso"
    );
}

#[test]
fn nrom_16k_salto_indireto_para_espelho_baixo() {
    // Antarctic Adventure e NROM-128: PRG 16 KiB espelhada em
    // $8000-$BFFF e $C000-$FFFF. Salto indireto para $8xxx tem que
    // encontrar o codigo canonizado na janela alta, nao cair na
    // armadilha do despachante.
    let mut prg = vec![0u8; 16 * 1024];
    // RESET $8000: JSR $8020 (descobre a rotina); LDA #$20; STA $10;
    // LDA #$80; STA $11; JMP ($0010) -> $8020 pela janela baixa.
    prg[0x0000..0x000f].copy_from_slice(&[
        0x20, 0x20, 0x80, // JSR $8020
        0xa9, 0x20, 0x85, 0x10, // LDA #$20; STA $10
        0xa9, 0x80, 0x85, 0x11, // LDA #$80; STA $11
        0x6c, 0x10, 0x00, // JMP ($0010)
        0xea,
    ]);
    // Rotina $8020: INC $12; RTS. Chamada direta e depois via indireto:
    // $12 tem que chegar a 2.
    prg[0x0020..0x0024].copy_from_slice(&[0xe6, 0x12, 0x60, 0x40]);
    let base = prg.len() - 6;
    prg[base..base + 2].copy_from_slice(&0x8023u16.to_le_bytes()); // NMI -> RTI
    prg[base + 2..base + 4].copy_from_slice(&0x8000u16.to_le_bytes()); // RESET
    prg[base + 4..base + 6].copy_from_slice(&0x8023u16.to_le_bytes());
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"NES\x1a");
    bytes.push(1); // PRG 16 KiB
    bytes.push(1); // CHR 8 KiB
    bytes.push(0x01); // espelhamento vertical
    bytes.extend_from_slice(&[0; 9]);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&vec![0u8; 8 * 1024]);
    let simulador = gerar_e_simular(&bytes, 600_000);
    assert_eq!(
        simulador.ler(0xc012),
        2,
        "salto indireto para o espelho baixo nao executou a rotina"
    );
}

#[test]
fn hud_do_topo_vai_para_camada_window() {
    // Placar nas linhas 3-4 da nametable (como o Antarctic Adventure:
    // SCORE/TIME fora do corte 160x144), linha 5 vazia, BG ligado e
    // rolagem zero: a faixa de 3 linhas (24 px, com a linha 5 de
    // respiro abaixo da segunda linha de texto) tem que aparecer no
    // mapa da Window ($9C00), com LCDC bits 6+5, WY=0 e WX=7, sem
    // mexer no mapa principal $9800 (linha 10 do corte continua
    // vazia).
    let montar = |quantidade: u8| {
        montar_rom_nes(
            &[
                (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
                // $2006 = $2066 (linha 3, coluna 6); escreve tiles $24
                (0xc005, &[0xa9, 0x20, 0x8d, 0x06, 0x20, 0xa9, 0x66, 0x8d, 0x06, 0x20]),
                (0xc00f, &[0xa2, quantidade]),       // LDX #quantidade
                (0xc011, &[0xa9, 0x24, 0x8d, 0x07, 0x20]), // LDA #$24; STA $2007
                (0xc016, &[0xca, 0xd0, 0xf8]),       // DEX; BNE $C011
                // Rolagem zero, NMI ligado, mascara BG+sprites
                (0xc019, &[0xa9, 0x00, 0x8d, 0x05, 0x20, 0x8d, 0x05, 0x20]),
                (0xc021, &[0xa9, 0x80, 0x8d, 0x00, 0x20, 0xa9, 0x1e, 0x8d, 0x01, 0x20]),
                (0xc02b, &[0x4c, 0x2b, 0xc0]),       // JMP $C02B
                (0xc030, &[0x40]),                   // RTI
            ],
            0xc030,
            0xc000,
            None,
        )
    };
    // 40 tiles a partir da linha 3, coluna 6: linhas 3-4 densas.
    let mut simulador = gerar_e_simular(&montar(40), 3_000_000);
    for _ in 0..200_000 {
        if simulador.ler(0xff44) >= 144 {
            break;
        }
        simulador.passo().unwrap();
    }
    // No VBlank a Window pode estar momentaneamente desligada pelo
    // STAT de LY=24 (o VBlank religa): o que importa e o mapa $9C00
    // selecionado, o HUD ativo e o LYC no fim da faixa.
    assert_eq!(simulador.ler(0xff40) & 0x40, 0x40, "mapa da Window nao e $9C00");
    assert_eq!(simulador.ler(0xcb29), 1, "HUD_ATIVO");
    assert_eq!(simulador.ler(0xff45), 24, "LYC no fim da faixa de 3 linhas");
    assert_eq!(simulador.ler(0xff4a), 0, "WY");
    assert_eq!(simulador.ler(0xff4b), 7, "WX");
    // Faixa comprimida 256->160: mapa da Window usa os tiles de
    // destino 0-19, 20-39 e 40-59 (renderizados em $9000), nao os
    // tiles fonte do NES. A terceira linha e a linha fonte 5, o
    // respiro abaixo da segunda linha do placar.
    assert_eq!(simulador.ler(0xff8e), 3, "FAIXA_LINHA do HUD");
    assert_eq!(simulador.ler(0x9c00), 0, "primeiro tile comprimido na Window");
    assert_eq!(simulador.ler(0x9c13), 19, "ultimo tile da linha 3 comprimida");
    assert_eq!(simulador.ler(0x9c20), 20, "linha 4 comprimida na Window");
    assert_eq!(simulador.ler(0x9c40), 40, "linha 5 (respiro) na Window");
    assert_eq!(simulador.ler(0x9c53), 59, "ultimo tile da faixa");
    assert_eq!(simulador.ler(0x9800), 0x00, "mapa principal nao pode mudar");
    // Faixa quase vazia (1 tile, abaixo do limiar): Window desligada, tela da 0.5.1.
    let simulador = gerar_e_simular(&montar(1), 3_000_000);
    assert_eq!(simulador.ler(0xff40) & 0x20, 0x00, "Window ligou sem HUD");
}

#[test]
fn logo_do_titulo_vai_para_faixa_comprimida() {
    // Logo denso nas linhas 10-11 ocupando as colunas fora do corte
    // (como o ANTARCTIC ADVENTURE), linhas 12-13 vazias e HUD vazio:
    // a faixa comprimida de 3 linhas tem que ativar com a linha
    // fonte 9, a linha vazia de respiro acima do logo (sem ela o
    // topo das letras colava na borda da tela).
    let rom = montar_rom_nes(
        &[
            (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
            // $2006 = $2140 (linha 10, coluna 0); escreve 64 tiles $24
            (0xc005, &[0xa9, 0x21, 0x8d, 0x06, 0x20, 0xa9, 0x40, 0x8d, 0x06, 0x20]),
            (0xc00f, &[0xa2, 64]),
            (0xc011, &[0xa9, 0x24, 0x8d, 0x07, 0x20]),
            (0xc016, &[0xca, 0xd0, 0xf8]),
            (0xc019, &[0xa9, 0x00, 0x8d, 0x05, 0x20, 0x8d, 0x05, 0x20]),
            (0xc021, &[0xa9, 0x90, 0x8d, 0x00, 0x20, 0xa9, 0x1e, 0x8d, 0x01, 0x20]),
            (0xc02b, &[0x4c, 0x2b, 0xc0]),
            (0xc030, &[0x40]),
        ],
        0xc030,
        0xc000,
        None,
    );
    let mut simulador = gerar_e_simular(&rom, 3_000_000);
    for _ in 0..200_000 {
        if simulador.ler(0xff44) >= 144 {
            break;
        }
        simulador.passo().unwrap();
    }
    assert_eq!(simulador.ler(0xcb29), 1, "faixa do logo ativa");
    assert_eq!(simulador.ler(0xff8e), 9, "FAIXA_LINHA do logo (respiro na 9)");
    // Etapa 6: faixa do logo em WY=16 (Konami do BG acima);
    // STAT em LY=16 poe tiles com sinal e reagenda LYC=40, o
    // fim da faixa, onde SCY=40 sobe copyright/menu.
    assert_eq!(simulador.ler(0xff45), 40, "LYC no fim da faixa do logo");
    assert_eq!(simulador.ler(0x9c00), 0, "linha de respiro comprimida");
    assert_eq!(simulador.ler(0x9c13), 19, "ultimo tile do respiro");
    assert_eq!(simulador.ler(0x9c20), 20, "primeira linha do logo comprimido");
    assert_eq!(simulador.ler(0x9c40), 40, "segunda linha do logo comprimido");
    assert_eq!(simulador.ler(0x9c53), 59, "ultimo tile da faixa");
}

#[test]
fn oam_seleciona_sprites_visiveis_alem_do_indice_40() {
    // Os 40 primeiros sprites escondidos e o visivel no indice 40
    // (como o pinguim do Antarctic, indices 39-63): a conversao tem
    // que selecionar os visiveis no corte, nao truncar nos 40
    // primeiros da OAM.
    let rom = montar_rom_nes(
        &[
            (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
            // Preenche $0200-$02FF com $FF (sprites escondidos)
            (0xc005, &[0xa2, 0x00, 0xa9, 0xff]),
            (0xc009, &[0x9d, 0x00, 0x02, 0xe8, 0xd0, 0xfa]),
            // Sprite 40 em $02A0: Y=100, tile=5, attr=0, X=78
            (0xc00f, &[0xa9, 100, 0x8d, 0xa0, 0x02, 0xa9, 5, 0x8d, 0xa1, 0x02]),
            (0xc019, &[0xa9, 0x00, 0x8d, 0xa2, 0x02, 0xa9, 78, 0x8d, 0xa3, 0x02]),
            (0xc023, &[0xa9, 0x02, 0x8d, 0x14, 0x40]), // DMA OAM
            (0xc028, &[0xa9, 0x00, 0x8d, 0x05, 0x20, 0x8d, 0x05, 0x20]),
            (0xc030, &[0xa9, 0x80, 0x8d, 0x00, 0x20, 0xa9, 0x1e, 0x8d, 0x01, 0x20]),
            (0xc03a, &[0x4c, 0x3a, 0xc0]),
            (0xc040, &[0x40]),
        ],
        0xc040,
        0xc000,
        None,
    );
    let mut simulador = gerar_e_simular(&rom, 3_000_000);
    for _ in 0..200_000 {
        if simulador.ler(0xff44) >= 144 {
            break;
        }
        simulador.passo().unwrap();
    }
    // A preparacao completa pode ser pulada por ate 2 VBlanks com
    // NMI na fila (desempenho): esperar a apresentacao acontecer.
    for _ in 0..60 {
        for _ in 0..2_000 {
            simulador.passo().unwrap();
        }
        if simulador.ler(0xfe00) == 69 {
            break;
        }
    }
    // Cena estatica sem rolagem: corte centrado (etapa 15), Y=100-31.
    assert_eq!(simulador.ler(0xfe00), 69, "Y do sprite visivel selecionado");
    assert_eq!(simulador.ler(0xfe01), 38, "X do sprite visivel selecionado");
    assert_eq!(simulador.ler(0xfe02), 5, "tile do sprite visivel selecionado");
}
