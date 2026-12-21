// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// Equivalência das fusões de laços quentes (protótipo etapa 11):
// gera a ROM com e sem fusões (NES2GBC_FUSOES), roda as duas no
// simulador SM83 até o título (para a PRG morar na WRAM), sequestra
// o PC para a cabeça de cada laço com estado controlado e compara o
// estado final exato ao chegar na saída: A/X/Y/P residentes, S,
// SP nativo, banco WRAM e toda a RAM do NES ($C000-$C7FF, inclui a
// pilha emulada). Casos de guarda falhada têm de cair no laço
// original e dar o mesmo estado. Também grava as duas ROMs em
// /tmp/fusoes_antes.gbc e /tmp/fusoes_depois.gbc (medição PyBoy).
//
// Uso: fusao_equivalencia <rom.nes>

use std::collections::BTreeMap;

fn gerar(bytes: &[u8], fusoes: &str) -> gerar::ResultadoGeracao {
    std::env::set_var("NES2GBC_FUSOES", fusoes);
    let rom = ines::analisar(bytes).unwrap();
    let mut oraculo = semantica::oraculo::Oraculo::novo(&rom).unwrap();
    oraculo.executar_quadros(1800, semantica::roteiro_botoes);
    let trace = oraculo.trace().clone();
    let programa = semantica::ir_semantica::elevar(&rom, Some(&trace)).unwrap();
    gerar::gerar_semantico(&rom, &programa, Some((&trace, 1800))).unwrap()
}

fn mapa(resultado: &gerar::ResultadoGeracao) -> BTreeMap<u16, (u8, u16)> {
    resultado
        .mapa_codigo
        .iter()
        .map(|(banco, gbc, nes)| (*nes, (*banco, *gbc)))
        .collect()
}

#[derive(Clone)]
struct Caso {
    nome: String,
    cabeca: u16,
    saida: u16,
    a: u8,
    x: u8,
    y: u8,
    p: u8,
    zp: Vec<(u8, u8)>,
}

#[derive(PartialEq, Debug)]
struct EstadoFinal {
    a: u8,
    x: u8,
    y: u8,
    p: u8,
    s: u8,
    sp: u16,
    banco_wram: u8,
    ram: Vec<u8>,
    ciclos: u64,
}

fn rodar_caso(resultado: &gerar::ResultadoGeracao, caso: &Caso) -> EstadoFinal {
    let mapa = mapa(resultado);
    let (banco_cabeca, gbc_cabeca) = mapa[&caso.cabeca];
    let (banco_saida, gbc_saida) = mapa[&caso.saida];
    let mut sim = sm83::Simulador::novo(resultado.rom_gbc.clone());
    // Boot + título: PRG copiada para a WRAM e runtime assentado.
    let mut anterior = sim.ler(0xc81a);
    let mut quadros = 0u32;
    while quadros < 30 {
        sim.passo().expect("simulador parou no boot");
        let atual = sim.ler(0xc81a);
        if atual != anterior {
            quadros += atual.wrapping_sub(anterior) as u32;
            anterior = atual;
        }
    }
    // Sequestro: sem interrupções, sem NMI/tick pendente, RAM do NES
    // com padrão determinístico (pilha emulada incluída).
    sim.escrever(0xffff, 0); // IE
    sim.escrever(0xff80, 0); // NMI_PENDENTE
    sim.escrever(0xcb26, 0); // EM_NMI
    for i in 0..0x800u16 {
        sim.escrever(0xc000 + i, (i as u8).wrapping_mul(37).wrapping_add(11));
    }
    for (zp, valor) in &caso.zp {
        sim.escrever(0xc000 + *zp as u16, *valor);
    }
    sim.escrever(0xff85, 0xfd); // ESTADO_S
    sim.b = caso.a;
    sim.c = caso.x;
    sim.d = caso.y;
    sim.e = caso.p;
    sim.a = 0x5a;
    sim.h = 0x12;
    sim.l = 0x34;
    sim.sp = 0xfffe;
    sim.escrever(0x2000, banco_cabeca);
    sim.pc = gbc_cabeca;
    let ciclos_inicio = sim.ciclos;
    let mut passos = 0u64;
    loop {
        if sim.pc == gbc_saida && sim.banco_rom_atual() as u8 == banco_saida {
            break;
        }
        sim.passo().expect("simulador parou no caso");
        passos += 1;
        assert!(passos < 2_000_000, "caso {} nao terminou", caso.nome);
    }
    EstadoFinal {
        a: sim.b,
        x: sim.c,
        y: sim.d,
        p: sim.e,
        s: sim.ler(0xff85),
        sp: sim.sp,
        banco_wram: sim.ler(0xff70) & 7,
        ram: (0..0x800u16).map(|i| sim.ler(0xc000 + i)).collect(),
        ciclos: sim.ciclos - ciclos_inicio,
    }
}

fn main() {
    let caminho = std::env::args()
        .nth(1)
        .expect("uso: fusao_equivalencia <rom.nes>");
    let bytes = std::fs::read(&caminho).unwrap();
    let antes = gerar(&bytes, "nenhuma");
    let depois = gerar(&bytes, "ambas");
    std::fs::write("/tmp/fusoes_antes.gbc", &antes.rom_gbc).unwrap();
    std::fs::write("/tmp/fusoes_depois.gbc", &depois.rom_gbc).unwrap();
    println!("relatorio depois:\n{}", depois.relatorio);

    let mut casos: Vec<Caso> = Vec::new();
    // Cópia $C474/$C482 (contador $90): normais, fronteiras e guarda.
    for (cabeca, saida) in [(0xc474u16, 0xc47fu16), (0xc482, 0xc48d)] {
        for (nome, x, y, n, p) in [
            ("normal", 0u8, 0u8, 0x10u8, 0x24u8),
            ("um", 0, 0, 1, 0xe5),
            ("fronteira256", 240, 240, 16, 0x24),
            ("guarda-x-vira", 241, 0, 16, 0x24),
            ("guarda-y-vira", 0, 250, 16, 0xa5),
            ("n-zero-256", 0, 0, 0, 0x24),
            ("guarda-n-zero-x", 3, 0, 0, 0x24),
            ("meio", 100, 50, 37, 0x6d),
        ] {
            casos.push(Caso {
                nome: format!("copia ${cabeca:04X} {nome}"),
                cabeca,
                saida,
                a: 0x77,
                x,
                y,
                p,
                zp: vec![(0x90, n)],
            });
        }
    }
    // Metasprite $E549 (ponteiro $8C, somas $E0/$E1, limite $20).
    let meta = |nome: &str, x: u8, y: u8, ponteiro: u16, soma0: u8, soma1: u8, p: u8| Caso {
        nome: format!("metasprite {nome}"),
        cabeca: 0xe549,
        saida: 0xe588,
        a: 0x77,
        x,
        y,
        p,
        zp: vec![
            (0x8c, ponteiro as u8),
            (0x8d, (ponteiro >> 8) as u8),
            (0xe0, soma0),
            (0xe1, soma1),
        ],
    };
    casos.push(meta("normal", 0, 0, 0xeac5, 0x30, 0xf0, 0x24));
    casos.push(meta("somas-overflow", 0, 0, 0xeb45, 0x7f, 0x80, 0xe5));
    casos.push(meta("uma-volta", 192, 0x1e, 0xec05, 0x10, 0x20, 0x24));
    casos.push(meta("meio", 64, 0x10, 0xeac5, 0x00, 0xff, 0x6d));
    casos.push(meta("guarda-y-limite", 0, 0x20, 0xeac5, 0x30, 0xf0, 0x24));
    casos.push(meta("guarda-y-acima", 0, 0x22, 0xeac5, 0x30, 0xf0, 0x24));
    casos.push(meta("guarda-x-vira", 193, 0, 0xeac5, 0x30, 0xf0, 0x24));
    casos.push(meta("guarda-ponteiro-ram", 0, 0, 0x0200, 0x30, 0xf0, 0x24));
    casos.push(meta("guarda-ponteiro-outro-trecho", 0, 0, 0xcac5, 0x30, 0xf0, 0x24));
    casos.push(meta("guarda-ponteiro-cruza-trecho", 0, 0, 0xeff0, 0x30, 0xf0, 0x24));
    casos.push(meta("ponteiro-espelho-8000", 0, 0, 0xaac5, 0x30, 0xf0, 0x24));

    // Preencher stride $E630 (ponteiro $86, limite $30, passo 4).
    let stride = |nome: &str, y: u8, ponteiro: u16, p: u8| Caso {
        nome: format!("stride {nome}"),
        cabeca: 0xe630,
        saida: 0xe641,
        a: 0x77,
        x: 0x42,
        y,
        p,
        zp: vec![(0x86, ponteiro as u8), (0x87, (ponteiro >> 8) as u8)],
    };
    casos.push(stride("normal", 0, 0x0200, 0x24));
    casos.push(stride("meio", 16, 0x02f0, 0xe5));
    casos.push(stride("ultima-volta", 44, 0x0200, 0x24));
    casos.push(stride("guarda-ponteiro-ppu", 0, 0x2000, 0x24));
    casos.push(stride("guarda-ponteiro-rom", 0, 0x8000, 0x24));
    casos.push(stride("sram", 0, 0x6000, 0x24));
    casos.push(stride("guarda-cruza-espelho", 0, 0x07f0, 0x24));
    casos.push(stride("guarda-sobrescreve-zp", 0, 0x0082, 0x24));
    casos.push(stride("pagina0-segura", 0, 0x00a0, 0x24));
    // Copia indireta4 $E5AB (destino $84, somas $92/$91, limite $10).
    let ind4 = |nome: &str, x: u8, y: u8, ponteiro: u16, soma0: u8, soma1: u8, p: u8| Caso {
        nome: format!("indireta4 {nome}"),
        cabeca: 0xe5ab,
        saida: 0xe5d1,
        a: 0x77,
        x,
        y,
        p,
        zp: vec![
            (0x84, ponteiro as u8),
            (0x85, (ponteiro >> 8) as u8),
            (0x92, soma0),
            (0x91, soma1),
        ],
    };
    casos.push(ind4("normal", 0, 0, 0x0200, 0x30, 0xf0, 0x24));
    casos.push(ind4("somas-overflow", 0, 0, 0x0200, 0x7f, 0x80, 0xe5));
    casos.push(ind4("meio", 240, 8, 0x02f0, 0x00, 0xff, 0x6d));
    casos.push(ind4("guarda-x-vira", 249, 0, 0x0200, 0x30, 0xf0, 0x24));
    casos.push(ind4("guarda-ponteiro-rom", 0, 0, 0x8000, 0x30, 0xf0, 0x24));
    casos.push(ind4("guarda-cruza-espelho", 0, 0, 0x07f8, 0x30, 0xf0, 0x24));
    casos.push(ind4("guarda-sobrescreve-zp", 0, 0, 0x0080, 0x30, 0xf0, 0x24));
    casos.push(ind4("pagina0-segura", 0, 0, 0x00a0, 0x30, 0xf0, 0x24));

    // Casos aleatórios determinísticos (LCG) nos dois padrões,
    // incluindo guardas que falham: o estado final tem de ser o
    // mesmo com e sem fusão. Y ímpar no metasprite é laço infinito
    // no original (nunca iguala o limite par): fora da amostra.
    let mut semente = 0x1234_5678u32;
    let mut aleatorio = move || {
        semente = semente.wrapping_mul(1664525).wrapping_add(1013904223);
        (semente >> 24) as u8
    };
    for i in 0..40 {
        casos.push(Caso {
            nome: format!("copia aleatorio {i}"),
            cabeca: if i % 2 == 0 { 0xc474 } else { 0xc482 },
            saida: if i % 2 == 0 { 0xc47f } else { 0xc48d },
            a: aleatorio(),
            x: aleatorio(),
            y: aleatorio(),
            p: aleatorio() | 0x20,
            zp: vec![(0x90, aleatorio())],
        });
        let ponteiros = [0xeac5u16, 0xeae5, 0xeb05, 0xec25, 0x0200, 0xcac5, 0xeff0];
        casos.push(meta(
            &format!("aleatorio {i}"),
            aleatorio(),
            aleatorio() & 0xfe,
            ponteiros[(aleatorio() % 7) as usize],
            aleatorio(),
            aleatorio(),
            aleatorio() | 0x20,
        ));
    }

    for i in 0..20 {
        casos.push(stride(
            &format!("aleatorio {i}"),
            (aleatorio() % 12) * 4,
            0x0200 | (aleatorio() as u16),
            aleatorio() | 0x20,
        ));
        casos.push(ind4(
            &format!("aleatorio {i}"),
            aleatorio(),
            (aleatorio() % 4) * 4,
            0x0200 | (aleatorio() as u16),
            aleatorio(),
            aleatorio(),
            aleatorio() | 0x20,
        ));
    }

    let mut falhas = 0;
    for caso in &casos {
        let estado_antes = rodar_caso(&antes, caso);
        let estado_depois = rodar_caso(&depois, caso);
        let ciclos_antes = estado_antes.ciclos;
        let ciclos_depois = estado_depois.ciclos;
        let igual = estado_antes.a == estado_depois.a
            && estado_antes.x == estado_depois.x
            && estado_antes.y == estado_depois.y
            && estado_antes.p == estado_depois.p
            && estado_antes.s == estado_depois.s
            && estado_antes.sp == estado_depois.sp
            && estado_antes.banco_wram == estado_depois.banco_wram
            && estado_antes.ram == estado_depois.ram;
        if !igual {
            falhas += 1;
            println!("FALHA {}", caso.nome);
            println!("  antes:  {estado_antes:?}");
            println!("  depois: {estado_depois:?}");
        } else {
            println!(
                "ok {:42} ciclos {} -> {}",
                caso.nome, ciclos_antes, ciclos_depois
            );
        }
    }
    println!(
        "equivalencia: {}/{} casos exatos",
        casos.len() - falhas,
        casos.len()
    );
    assert_eq!(falhas, 0);
}
