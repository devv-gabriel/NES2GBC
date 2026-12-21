// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Testes de ponta a ponta do caminho semântico (etapa 3): ROM de NES
//! sintético -> oráculo/IR elevada -> rebaixador -> .gbc -> simulador
//! SM83 -> conferência da memória. Exercita flags preguiçosas no bloco,
//! shims gerados por efeito ($2000/$2001), JSR/RTS e laços com fronteira
//! de NMI na cabeça.

use sm83::Simulador;

fn montar_rom_nes(programa: &[(u16, &[u8])], nmi: u16, reset: u16) -> Vec<u8> {
    let mut prg = vec![0u8; 32 * 1024];
    for (endereco, bytes) in programa {
        let inicio = (*endereco as usize) & 0x7fff;
        prg[inicio..inicio + bytes.len()].copy_from_slice(bytes);
    }
    let base = prg.len() - 6;
    prg[base..base + 2].copy_from_slice(&nmi.to_le_bytes());
    prg[base + 2..base + 4].copy_from_slice(&reset.to_le_bytes());
    prg[base + 4..base + 6].copy_from_slice(&nmi.to_le_bytes());
    let chr = vec![0u8; 8 * 1024];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"NES\x1a");
    bytes.push(2);
    bytes.push(1);
    bytes.extend_from_slice(&[0; 10]);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&chr);
    bytes
}

fn gerar_semantico_e_simular(rom_nes: &[u8], passos: usize) -> (Simulador, String) {
    let rom = ines::analisar(rom_nes).unwrap();
    let programa = semantica::ir_semantica::elevar(&rom, None).unwrap();
    let resultado = gerar::gerar_semantico(&rom, &programa, None).unwrap();
    assert_eq!(&resultado.rom_gbc[0x0134..0x013b], b"NES2GBC");
    assert_eq!(resultado.rom_gbc[0x0147], 0x1a);
    let mut simulador = Simulador::novo(resultado.rom_gbc);
    simulador.executar_passos(passos).unwrap();
    (simulador, resultado.relatorio)
}

#[test]
fn flags_preguicosas_shims_e_subrotina() {
    // RESET: SEI, CLD, pilha, desliga PPU pelos shims ($2000/$2001),
    // LDA/AND/CMP/BEQ, laço INX/CPX/BNE, ADC com overflow + PHP/PLA,
    // laço INC/LDA/CMP/BNE, JSR sub, JMP para si.
    let rom = montar_rom_nes(
        &[
            (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a]),
            (0xc005, &[0xa9, 0x00, 0x8d, 0x00, 0x20, 0x8d, 0x01, 0x20]),
            (
                0xc00d,
                &[0xa9, 0x0f, 0x29, 0x0f, 0xc9, 0x0f, 0xf0, 0x02, 0xa9, 0xee, 0x85, 0x10],
            ),
            (0xc019, &[0xa2, 0x00, 0xe8, 0xe0, 0x0a, 0xd0, 0xfb]),
            (
                0xc020,
                &[0x18, 0xa9, 0x50, 0x69, 0x50, 0x85, 0x11, 0x08, 0x68, 0x85, 0x12],
            ),
            (
                0xc02b,
                &[0xa9, 0x00, 0x85, 0x13, 0xe6, 0x13, 0xa5, 0x13, 0xc9, 0x05, 0xd0, 0xf8],
            ),
            (0xc037, &[0x20, 0x40, 0xc0, 0x4c, 0x3a, 0xc0]),
            (0xc040, &[0xa9, 0x42, 0x85, 0x14, 0x60]),
            (0xc050, &[0x40]),
        ],
        0xc050,
        0xc000,
    );
    let (simulador, relatorio) = gerar_semantico_e_simular(&rom, 8_000_000);
    assert_eq!(simulador.ler(0xc010), 0x0f, "AND/CMP/BEQ com flags preguiçosas");
    assert_eq!(simulador.ler(0xc011), 0xa0, "ADC $50+$50");
    // P empilhado: N=1, V=1, U=1, B=1, I=1 (SEI), Z=0, C=0.
    assert_eq!(simulador.ler(0xc012), 0xf4, "PHP depois do ADC");
    assert_eq!(simulador.ler(0xc013), 0x05, "laço INC/LDA/CMP/BNE");
    assert_eq!(simulador.ler(0xc014), 0x42, "JSR/RTS pelo rebaixador");
    assert!(
        relatorio.contains("shims gerados especificos"),
        "relatorio: {relatorio}"
    );
    assert!(relatorio.contains("definir_controle_ppu"), "relatorio: {relatorio}");
    assert!(relatorio.contains("definir_mascara_ppu"), "relatorio: {relatorio}");
}

#[test]
fn espera_vblank_e_contador_por_quadro() {
    // RESET: SEI, CLD, pilha, desliga PPU, JSR sub ($42 em $10),
    // laço BIT $2002/BPL incrementando $10 a cada quadro (shim de
    // leitura de estado + fronteira na cabeça do laço).
    let rom = montar_rom_nes(
        &[
            (0xc000, &[0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xa9, 0x00, 0x8d, 0x00, 0x20]),
            (0xc00a, &[0x20, 0x20, 0xc0]),
            (0xc00d, &[0x2c, 0x02, 0x20]),
            (0xc010, &[0x10, 0xfb]),
            (0xc012, &[0xe6, 0x10]),
            (0xc014, &[0x4c, 0x0d, 0xc0]),
            (0xc020, &[0xa9, 0x42, 0x85, 0x10, 0x60]),
            (0xc030, &[0x40]),
        ],
        0xc030,
        0xc000,
    );
    let (simulador, relatorio) = gerar_semantico_e_simular(&rom, 1_200_000);
    assert!(
        simulador.ler(0xc010) > 0x42,
        "contador = {:#x}",
        simulador.ler(0xc010)
    );
    assert!(relatorio.contains("ler_estado_ppu"), "relatorio: {relatorio}");
}


#[test]
fn perfil_padrao_identico_e_ajuste_muda_constante() {
    // Etapa 9: sem perfil informado = automatico = mesma ROM; ajuste
    // de teto de fila vira constante diferente na ROM (resolvido no
    // PC, sem custo de interpretacao no GBC); relatorio declara a
    // origem de cada decisao.
    let rom_nes = semantica::roms_sinteticas::rom_uxrom();
    let rom = ines::analisar(&rom_nes).unwrap();
    let programa = semantica::ir_semantica::elevar(&rom, None).unwrap();
    let automatico = gerar::gerar_semantico(&rom, &programa, None).unwrap();
    let resolvido = perfil::resolver_automatico(&rom);
    let explicito =
        gerar::gerar_semantico_com_perfil(&rom, &programa, None, &resolvido).unwrap();
    assert_eq!(automatico.rom_gbc, explicito.rom_gbc);
    assert!(automatico.relatorio.contains("perfil de configuracao"));
    assert!(automatico.relatorio.contains("mapper 2"));

    let mut ajustes = perfil::PerfilParcial::default();
    perfil::aplicar_decisao(&mut ajustes, "desempenho.teto_fila_nmi", "8").unwrap();
    let com_ajuste = perfil::resolver(&rom, None, false, Some(&ajustes));
    let ajustado =
        gerar::gerar_semantico_com_perfil(&rom, &programa, None, &com_ajuste).unwrap();
    assert_ne!(automatico.rom_gbc, ajustado.rom_gbc);
    assert!(ajustado.relatorio.contains("ajuste manual"));
}

#[test]
fn perfil_cnrom_e_recusas_claras() {
    let rom_nes = semantica::roms_sinteticas::rom_cnrom();
    let rom = ines::analisar(&rom_nes).unwrap();
    let programa = semantica::ir_semantica::elevar(&rom, None).unwrap();
    let resolvido = perfil::resolver_automatico(&rom);
    assert!(resolvido.camadas.iter().any(|c| c.contains("mapper 3")));
    gerar::gerar_semantico_com_perfil(&rom, &programa, None, &resolvido).unwrap();

    // Politica reconhecida mas sem materializacao: recusa clara.
    let mut ajustes = perfil::PerfilParcial::default();
    perfil::aplicar_decisao(&mut ajustes, "tela.politica", "camera").unwrap();
    let com_camera = perfil::resolver(&rom, None, false, Some(&ajustes));
    let erro = gerar::gerar_semantico_com_perfil(&rom, &programa, None, &com_camera)
        .unwrap_err()
        .to_string();
    assert!(erro.contains("camera"), "{erro}");

    // Tick ligado sem prova na IR sintetica: recusa clara.
    let mut ajustes = perfil::PerfilParcial::default();
    perfil::aplicar_decisao(&mut ajustes, "som.tick_desacoplado", "ligado").unwrap();
    let com_tick = perfil::resolver(&rom, None, false, Some(&ajustes));
    let erro = gerar::gerar_semantico_com_perfil(&rom, &programa, None, &com_tick)
        .unwrap_err()
        .to_string();
    assert!(erro.contains("tick_desacoplado"), "{erro}");
}

#[test]
fn truque_pla_pla_rts_e_txs_no_nmi_nao_vazam_pilha() {
    // Etapa 11 (soak): dentro do NMI, PLA/PLA/RTS descarta um nivel
    // de retorno e TXS abandona quadros; sem reconciliar a pilha
    // nativa no RTI, cada quadro vazava 4 bytes de SP ate invadir a
    // HRAM e congelar a ROM. O contador $10 tem de avancar muitos
    // quadros e $11 (continuacao descartada) nunca.
    let rom = montar_rom_nes(
        &[
            // RESET: SEI, CLD, pilha, NMI ligado, CLI, laço.
            (
                0xc000,
                &[0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xa9, 0x80, 0x8d, 0x00, 0x20, 0x58, 0x4c, 0x0b, 0xc0],
            ),
            // NMI: salva S, JSR sub, INC $10, RTI.
            (0xc020, &[0xba, 0x86, 0x12, 0x20, 0x30, 0xc0, 0xe6, 0x10, 0x40]),
            // sub: JSR truque, INC $11 (descartado), RTS.
            (0xc030, &[0x20, 0x40, 0xc0, 0xe6, 0x11, 0x60]),
            // truque: par = PLA/PLA/RTS; impar = TXS p/ S salvo + RTI.
            (
                0xc040,
                &[
                    0xa5, 0x10, 0x29, 0x01, 0xd0, 0x03, 0x68, 0x68, 0x60, 0xa6, 0x12, 0x9a, 0x4c,
                    0x50, 0xc0,
                ],
            ),
            // RTI do caminho TXS (INC $10 antes, como no retorno normal).
            (0xc050, &[0xe6, 0x10, 0x40]),
        ],
        0xc020,
        0xc000,
    );
    let (simulador, _relatorio) = gerar_semantico_e_simular(&rom, 200_000_000);
    let quadro = simulador.ler(0xc81a) as u16 | ((simulador.ler(0xc81b) as u16) << 8);
    assert!(quadro > 100, "quadros de logica = {quadro}");
    assert_eq!(simulador.ler(0xc011), 0, "continuacao descartada pelo truque");
}
