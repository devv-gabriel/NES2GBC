// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! CLI do nes2gbc.
//!
//! Sem dependencias externas nesta fase: o binario compila offline e igual
//! no Windows e no Linux. Quando a superficie de comandos crescer
//! (hints.toml, traces, build), reavaliamos clap/serde.

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const VERSAO: &str = "0.5.5";

fn uso() -> &'static str {
    "nes2gbc 0.5.5 - recompilador estatico NES -> Game Boy Color\n\
     \n\
     USO:\n\
     \x20 nes2gbc analisar <rom.nes> [--detalhes]\n\
     \x20 nes2gbc explicar <rom.nes> <endereco>   (ex.: $C000 ou 0xC000)\n\
     \x20 nes2gbc construir <rom.nes> <saida.gbc> [--sobrescrever] [--semantica]\n\
     \x20 nes2gbc gerar-rom-teste <saida.nes>\n\
     \x20 nes2gbc versao\n\
     \x20 nes2gbc ajuda\n\
     \n\
     ESTADO: parser iNES/NES 2.0, decodificador 6502, descoberta de codigo\n\
     (mapper 0/NROM), IR, backend SM83 opcode a opcode, runtime com shim\n\
     de PPU/joypad e geracao de ROM .gbc MBC5. Audio completo, mappers com\n\
     banco ainda sao trabalho em andamento. O layout multi-banco ja\n\
     comporta jogos NROM de 16/32 KiB como Antarctic Adventure."
}

fn ler_rom(caminho: &str) -> Result<ines::Rom, String> {
    let bytes = fs::read(caminho).map_err(|erro| format!("nao consegui ler {caminho}: {erro}"))?;
    ines::analisar(&bytes).map_err(|erro| format!("{caminho}: {erro}"))
}

/// Classifica o ROM inteiro para decidir o destino de cada parte no
/// GBC: codigo vira SM83, CHR vira tiles nos bancos de VRAM, texto e
/// tabelas ficam como dados na PRG copiada, acessos a PPU/APU/joypad
/// viram chamadas ao shim. O que nao se classifica e dito como tal.
fn classificar(rom: &ines::Rom, descoberta: &descobrir::Descoberta) {
    use mos6502::ModoEndereco;
    let (mut video, mut audio, mut joypad, mut dma_oam, mut paleta) = (0, 0, 0, 0, 0);
    for instrucao in descoberta.instrucoes.values() {
        if !matches!(
            instrucao.modo,
            ModoEndereco::Absoluto | ModoEndereco::AbsolutoX | ModoEndereco::AbsolutoY
        ) {
            continue;
        }
        match instrucao.operando {
            0x2000..=0x3fff => video += 1,
            0x4000..=0x4013 | 0x4015 | 0x4017 => audio += 1,
            0x4014 => dma_oam += 1,
            0x4016 => joypad += 1,
            _ => {}
        }
        if instrucao.operando == 0x2007 {
            paleta += 1;
        }
    }
    // Texto: sequencias imprimiveis fora do codigo descoberto.
    let base = if rom.prg.len() == 16 * 1024 { 0xc000usize } else { 0x8000 };
    let mut textos: Vec<(usize, String)> = Vec::new();
    let mut inicio: Option<usize> = None;
    for i in 0..=rom.prg.len() {
        let imprimivel = i < rom.prg.len()
            && !descoberta.bytes_codigo.contains(&i)
            && (0x20..=0x7e).contains(&rom.prg[i]);
        match (imprimivel, inicio) {
            (true, None) => inicio = Some(i),
            (false, Some(comeco)) => {
                if i - comeco >= 4 {
                    textos.push((
                        base + comeco,
                        String::from_utf8_lossy(&rom.prg[comeco..i]).into_owned(),
                    ));
                }
                inicio = None;
            }
            _ => {}
        }
    }
    // CHR: tiles em branco e desenhados por metade (pattern tables).
    let tiles = |metade: usize| -> (usize, usize) {
        let mut desenhados = 0;
        for tile in 0..256 {
            let ini = metade * 4096 + tile * 16;
            if ini + 16 <= rom.chr.len() && rom.chr[ini..ini + 16].iter().any(|b| *b != 0) {
                desenhados += 1;
            }
        }
        (desenhados, 256 - desenhados)
    };
    let (bg_desenhados, bg_brancos) = tiles(0);
    let (spr_desenhados, spr_brancos) = tiles(1);
    let dados = rom.prg.len() - descoberta.bytes_codigo.len();
    println!("classificacao do ROM (destino de cada parte no GBC):");
    println!(
        "  codigo: {} instrucoes, {} bytes -> SM83 traduzido em bancos MBC5",
        descoberta.instrucoes.len(),
        descoberta.bytes_codigo.len()
    );
    println!(
        "  dados/tabelas/texto: {dados} bytes da PRG fora do codigo -> copiados como dados, lidos pelo codigo traduzido"
    );
    println!(
        "  video: {video} acessos a $2000-$3FFF ({paleta} a $2007) -> shim de PPU, janela GDMA no VBlank"
    );
    println!(
        "  sprites: {dma_oam} DMA de OAM ($4014) -> OAM convertida e enviada por DMA FF46; pattern table 1: {spr_desenhados} tiles desenhados, {spr_brancos} em branco"
    );
    println!(
        "  fundo: pattern table 0: {bg_desenhados} tiles desenhados, {bg_brancos} em branco -> VRAM banco 0/1 conforme ctrl bit4"
    );
    println!(
        "  audio: {audio} acessos a APU ($4000-$4017) -> pulsos aproximados em CH1/CH2; triangulo/ruido/DPCM sem equivalente ainda"
    );
    println!("  joypad: {joypad} acessos a $4016 -> joypad do GBC amostrado");
    if textos.is_empty() {
        println!("  texto legivel: nenhum trecho ASCII fora do codigo (fonte pode ser tiles, nao texto)");
    } else {
        println!("  texto legivel: {} trecho(s), primeiros:", textos.len());
        for (endereco, texto) in textos.iter().take(8) {
            println!("    ${endereco:04X}: {texto:?}");
        }
    }
}


fn analisar(caminho: &str, detalhes: bool) -> Result<(), String> {
    let rom = ler_rom(caminho)?;
    let cabecalho = &rom.cabecalho;
    println!("arquivo: {caminho}");
    println!(
        "formato: {} | mapper {} ({}){} | espelhamento {} | bateria: {} | treinador: {}",
        if cabecalho.nes2 { "NES 2.0" } else { "iNES" },
        cabecalho.mapper,
        ines::nome_mapper(cabecalho.mapper),
        if cabecalho.submapper > 0 {
            format!(", submapper {}", cabecalho.submapper)
        } else {
            String::new()
        },
        cabecalho.espelhamento,
        if cabecalho.bateria { "sim" } else { "nao" },
        if cabecalho.treinador { "sim" } else { "nao" },
    );
    println!(
        "PRG: {} KiB | CHR: {} KiB{}",
        cabecalho.tamanho_prg / 1024,
        cabecalho.tamanho_chr / 1024,
        if cabecalho.tamanho_chr == 0 { " (CHR RAM)" } else { "" }
    );
    // Perfil do alvo atual: Antarctic Adventure (KONAMI-NROM-128).
    if cabecalho.mapper == 0 && cabecalho.tamanho_prg == 16 * 1024 && cabecalho.tamanho_chr == 8 * 1024 {
        let mut dados = rom.prg.clone();
        dados.extend_from_slice(&rom.chr);
        let crc = crc32(&dados);
        println!(
            "perfil: NROM-128 (PRG 16 KiB + CHR 8 KiB), compativel com Antarctic Adventure; CRC32 PRG+CHR = {crc:08X}{}",
            if crc == 0x163e_ccae {
                " (confere com a variante catalogada do Antarctic Adventure)"
            } else {
                ""
            }
        );
        if format!("{}", cabecalho.espelhamento) != "vertical" {
            println!(
                "aviso: a placa KONAMI-NROM-128 do Antarctic Adventure usa espelhamento vertical, \
                 mas o cabecalho deste arquivo diz {}; se a imagem sair errada, o cabecalho e o suspeito",
                cabecalho.espelhamento
            );
        }
    }
    if cabecalho.bytes_extras > 0 {
        println!("aviso: {} byte(s) extras apos PRG+CHR", cabecalho.bytes_extras);
    }

    if cabecalho.mapper != 0 {
        println!(
            "RESULTADO: nao suportado - mapper {} ({}); esta versao so converte mapper 0 (NROM)",
            cabecalho.mapper,
            ines::nome_mapper(cabecalho.mapper)
        );
        return Ok(());
    }
    let descoberta = match descobrir::descobrir(&rom) {
        Ok(descoberta) => descoberta,
        Err(erro) => {
            println!("RESULTADO: nao suportado - {erro}");
            return Ok(());
        }
    };

    print!("entradas:");
    for (nome, local) in &descoberta.entradas {
        print!(" {nome}={local}");
    }
    println!();
    println!(
        "codigo descoberto: {} instrucoes em {} blocos, {} funcoes (alvos de JSR)",
        descoberta.instrucoes.len(),
        descoberta.blocos.len(),
        descoberta.funcoes.len()
    );
    println!(
        "cobertura: {} de {} bytes da PRG classificados como codigo ({:.2}%); \
         o restante e dado ou desconhecido, nao afirmamos qual",
        descoberta.bytes_codigo.len(),
        descoberta.total_prg,
        descoberta.cobertura_percentual()
    );
    classificar(&rom, &descoberta);
    println!(
        "saltos indiretos nao resolvidos: {}",
        descoberta.saltos_indiretos_nao_resolvidos.len()
    );
    for local in &descoberta.saltos_indiretos_nao_resolvidos {
        let instrucao = descoberta.instrucoes[local];
        println!("  {local}: {}", instrucao.formatar(local.endereco));
    }
    println!("alvos fora da ROM: {}", descoberta.alvos_fora_da_rom.len());
    for (local, alvo) in &descoberta.alvos_fora_da_rom {
        println!("  {local}: alvo ${alvo:04X}");
    }
    println!(
        "conflitos de sobreposicao: {}",
        descoberta.conflitos_sobreposicao.len()
    );
    for local in &descoberta.conflitos_sobreposicao {
        println!("  {local}: salto para o meio de instrucao ja decodificada");
    }
    println!(
        "candidatos a tabela de salto (heuristica, revisar): {}",
        descoberta.candidatos_tabela_salto.len()
    );
    for candidato in &descoberta.candidatos_tabela_salto {
        println!(
            "  {}: {} com tabela em ${:04X}",
            candidato.local, candidato.idioma, candidato.tabela
        );
    }
    if !descoberta.avisos.is_empty() {
        println!("avisos:");
        for aviso in &descoberta.avisos {
            println!("  {aviso}");
        }
    }

    // Veredito explicito, antes dos detalhes: convertivel nao e promessa
    // de jogo perfeito, e risco nao e sucesso silencioso.
    let mut motivos: Vec<String> = Vec::new();
    if !descoberta.saltos_indiretos_nao_resolvidos.is_empty() {
        motivos.push(format!(
            "{} salto(s) indireto(s) nao resolvido(s)",
            descoberta.saltos_indiretos_nao_resolvidos.len()
        ));
    }
    if !descoberta.alvos_fora_da_rom.is_empty() {
        motivos.push(format!(
            "{} alvo(s) fora da ROM",
            descoberta.alvos_fora_da_rom.len()
        ));
    }
    if !descoberta.conflitos_sobreposicao.is_empty() {
        motivos.push(format!(
            "{} conflito(s) de sobreposicao",
            descoberta.conflitos_sobreposicao.len()
        ));
    }
    if motivos.is_empty() {
        println!("RESULTADO: convertivel sem risco conhecido (mapper 0/NROM)");
    } else {
        println!(
            "RESULTADO: convertivel COM RISCO - {}. Gerar o .gbc nao garante que o jogo rode.",
            motivos.join("; ")
        );
    }

    if detalhes {
        println!("\nfuncoes:");
        for funcao in &descoberta.funcoes {
            println!("  {funcao}");
        }
        println!("\nblocos basicos:");
        for bloco in &descoberta.blocos {
            let sucessores: Vec<String> = bloco
                .sucessores
                .iter()
                .map(|(tipo, destino)| format!("{tipo} -> {destino}"))
                .collect();
            println!(
                "  {} ({} instrucoes){}",
                bloco.inicio,
                bloco.instrucoes.len(),
                if sucessores.is_empty() {
                    String::new()
                } else {
                    format!(": {}", sucessores.join("; "))
                }
            );
        }
        println!("\ninstrucoes:");
        for (local, instrucao) in &descoberta.instrucoes {
            println!(
                "  {local}  {:<14} ; {} ciclo(s){}",
                instrucao.formatar(local.endereco),
                instrucao.ciclos,
                if instrucao.ciclo_extra_pagina { " (+1 cruzando pagina)" } else { "" }
            );
        }
    }
    Ok(())
}

fn crc32(dados: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in dados {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn analisar_endereco(texto: &str) -> Result<u16, String> {
    let limpo = texto
        .trim()
        .trim_start_matches('$')
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u16::from_str_radix(limpo, 16)
        .map_err(|_| format!("endereco invalido: {texto} (use $C000 ou 0xC000)"))
}

fn explicar(caminho: &str, endereco_texto: &str) -> Result<(), String> {
    let rom = ler_rom(caminho)?;
    let endereco = analisar_endereco(endereco_texto)?;
    let (local, instrucao) =
        descobrir::instrucao_em(&rom, endereco).map_err(|erro| erro.to_string())?;
    println!("{local}  {}", instrucao.formatar(local.endereco));
    println!(
        "opcode 0x{:02X} | {} byte(s) | {} ciclo(s) base{}",
        instrucao.codigo,
        instrucao.tamanho,
        instrucao.ciclos,
        if instrucao.ciclo_extra_pagina {
            " (+1 cruzando pagina)"
        } else {
            ""
        }
    );
    println!("Este endereco entra na traducao opcode a opcode se for alcancado pela descoberta; confira o veredito do comando analisar.");
    Ok(())
}

/// ROM sintetica NROM de 32 KiB, escrita a mao para testar o pipeline sem
/// nenhum ROM de jogo. Nao e um jogo: e um programa minimo com sub-rotina,
/// laco, espera de VBlank e uma tabela de salto pelo truque do RTS.
pub fn gerar_rom_teste() -> Vec<u8> {
    let mut prg = vec![0u8; 32 * 1024];
    let mut por = |endereco: u16, bytes: &[u8]| {
        let inicio = (endereco as usize) & 0x7fff;
        prg[inicio..inicio + bytes.len()].copy_from_slice(bytes);
    };

    // RESET em $C000
    por(0xc000, &[0x78]); // SEI
    por(0xc001, &[0xd8]); // CLD
    por(0xc002, &[0xa2, 0xff]); // LDX #$FF
    por(0xc004, &[0x9a]); // TXS
    por(0xc005, &[0xa9, 0x00]); // LDA #$00
    por(0xc007, &[0x8d, 0x00, 0x20]); // STA $2000 (PPUCTRL desligado)
    por(0xc00a, &[0x20, 0x20, 0xc0]); // JSR $C020
    por(0xc00d, &[0xa2, 0x00]); // LDX #$00 (indice da tabela de salto)
    por(0xc00f, &[0x20, 0x30, 0xc0]); // JSR $C030 (despachante)
    // espera de VBlank: BIT $2002 / BPL -5
    por(0xc012, &[0x2c, 0x02, 0x20]); // BIT $2002
    por(0xc015, &[0x10, 0xfb]); // BPL $C012
    por(0xc017, &[0xe6, 0x10]); // INC $10 (contador de quadros)
    por(0xc019, &[0x4c, 0x12, 0xc0]); // JMP $C012

    // sub-rotina em $C020: grava um valor e volta
    por(0xc020, &[0xa9, 0x42]); // LDA #$42
    por(0xc022, &[0x85, 0x10]); // STA $10
    por(0xc024, &[0x60]); // RTS

    // despachante em $C030 pelo truque do RTS (tabela em $C100, bytes
    // altos em $C101). Com X=0 ele salta para $C020 e o RTS de la volta
    // para depois do JSR $C030.
    por(0xc030, &[0xbd, 0x01, 0xc1]); // LDA $C101,X
    por(0xc033, &[0x48]); // PHA
    por(0xc034, &[0xbd, 0x00, 0xc1]); // LDA $C100,X
    por(0xc037, &[0x48]); // PHA
    por(0xc038, &[0x60]); // RTS
    // tabela: dois destinos menos 1 ($C020-1 e $C030-1), baixos e altos
    // intercalados a partir de $C100 no formato do idioma acima.
    por(0xc100, &[0x1f, 0xc0, 0x2f, 0xc0]);

    // NMI/IRQ em $C040: so retorna
    por(0xc040, &[0x40]); // RTI

    // vetores
    let base = prg.len() - 6;
    prg[base..base + 2].copy_from_slice(&0xc040u16.to_le_bytes()); // NMI
    prg[base + 2..base + 4].copy_from_slice(&0xc000u16.to_le_bytes()); // RESET
    prg[base + 4..base + 6].copy_from_slice(&0xc040u16.to_le_bytes()); // IRQ

    let mut bytes = Vec::with_capacity(16 + prg.len() + 8 * 1024);
    bytes.extend_from_slice(b"NES\x1a");
    bytes.push(2); // 32 KiB de PRG
    bytes.push(1); // 8 KiB de CHR
    bytes.extend_from_slice(&[0; 10]);
    bytes.extend_from_slice(&prg);
    bytes.extend_from_slice(&[0u8; 8 * 1024]); // CHR vazia
    bytes
}


/// Ponto de entrada do botao "Gerar ROM .gbc" da GUI: descobre o codigo,
/// traduz opcode a opcode para SM83 e escreve o ROM MBC5. Se qualquer
/// etapa falhar, nenhum arquivo de saida e criado ou alterado: escrevemos
/// primeiro num temporario ao lado e so renomeamos no sucesso.
fn construir(entrada: &str, saida: &str, sobrescrever: bool) -> Result<(), String> {
    construir_com(entrada, saida, sobrescrever, false)
}

/// Caminho da maquina semantica (etapa 3): oraculo executa o roteiro,
/// a IR e elevada guiada pelo trace e rebaixada para SM83 nativo com
/// shims gerados por efeito. O relatorio traz o custo estimado por
/// quadro contra o orcamento de velocidade dupla.
fn construir_com(
    entrada: &str,
    saida: &str,
    sobrescrever: bool,
    semantica: bool,
) -> Result<(), String> {
    if !saida.to_lowercase().ends_with(".gbc") {
        return Err(format!("a saida precisa terminar em .gbc: {saida}"));
    }
    if Path::new(saida).exists() && !sobrescrever {
        return Err(format!(
            "{saida} ja existe; confirme a sobrescrita na GUI ou use --sobrescrever"
        ));
    }
    let rom = ler_rom(entrada)?;
    if rom.cabecalho.mapper != 0 {
        return Err(format!(
            "RESULTADO: nao suportado - mapper {} ({}); esta versao so converte mapper 0 (NROM). Nenhum arquivo foi gerado.",
            rom.cabecalho.mapper,
            ines::nome_mapper(rom.cabecalho.mapper)
        ));
    }
    let resultado = if semantica {
        let mut oraculo = semantica::oraculo::Oraculo::novo(&rom)
            .map_err(|erro| format!("RESULTADO: oraculo recusou a ROM - {erro}"))?;
        let quadros = 1800u64;
        oraculo.executar_quadros(quadros, semantica::roteiro_botoes);
        let trace = oraculo.trace().clone();
        let programa = semantica::ir_semantica::elevar(&rom, Some(&trace))
            .map_err(|erro| format!("RESULTADO: elevacao falhou - {erro}"))?;
        gerar::gerar_semantico(&rom, &programa, Some((&trace, quadros)))
            .map_err(|erro| erro.to_string())?
    } else {
        let descoberta = descobrir::descobrir(&rom).map_err(|erro| {
            format!("RESULTADO: nao suportado - {erro}. Nenhum arquivo foi gerado.")
        })?;
        gerar::gerar(&rom, &descoberta).map_err(|erro| erro.to_string())?
    };
    let temporario = format!("{saida}.tmp-nes2gbc");
    fs::write(&temporario, &resultado.rom_gbc)
        .map_err(|erro| format!("nao consegui escrever {temporario}: {erro}"))?;
    if Path::new(saida).exists() {
        fs::remove_file(saida)
            .map_err(|erro| format!("nao consegui substituir {saida}: {erro}"))?;
    }
    fs::rename(&temporario, saida)
        .map_err(|erro| format!("nao consegui mover {temporario} para {saida}: {erro}"))?;
    println!("{}", resultado.relatorio);
    println!("saida: {saida}");
    Ok(())
}

fn gerar(caminho: &str) -> Result<(), String> {
    if Path::new(caminho).exists() {
        return Err(format!(
            "{caminho} ja existe; nao sobrescrevo. Escolha outro nome."
        ));
    }
    fs::write(caminho, gerar_rom_teste())
        .map_err(|erro| format!("nao consegui escrever {caminho}: {erro}"))?;
    println!("ROM sintetica escrita em {caminho} (NROM 32 KiB, sem conteudo de jogo)");
    Ok(())
}

fn executar(argumentos: &[String]) -> Result<(), String> {
    match argumentos {
        [] => {
            println!("{}", uso());
            Ok(())
        }
        [comando] if comando == "versao" || comando == "--versao" || comando == "-V" => {
            println!("nes2gbc {VERSAO}");
            Ok(())
        }
        [comando] if comando == "ajuda" || comando == "--help" || comando == "-h" => {
            println!("{}", uso());
            Ok(())
        }
        [comando, caminho] if comando == "analisar" => analisar(caminho, false),
        [comando, caminho, opcao] if comando == "analisar" && opcao == "--detalhes" => {
            analisar(caminho, true)
        }
        [comando, caminho, endereco] if comando == "explicar" => explicar(caminho, endereco),
        [comando, caminho] if comando == "gerar-rom-teste" => gerar(caminho),
        [comando, entrada, saida] if comando == "construir" => construir(entrada, saida, false),
        [comando, entrada, saida, opcao] if comando == "construir" && opcao == "--sobrescrever" => {
            construir(entrada, saida, true)
        }
        [comando, entrada, saida, opcao] if comando == "construir" && opcao == "--semantica" => {
            construir_com(entrada, saida, false, true)
        }
        [comando, entrada, saida, opcao1, opcao2]
            if comando == "construir"
                && ((opcao1 == "--semantica" && opcao2 == "--sobrescrever")
                    || (opcao1 == "--sobrescrever" && opcao2 == "--semantica")) =>
        {
            construir_com(entrada, saida, true, true)
        }
        _ => Err(format!("comando nao reconhecido.\n\n{}", uso())),
    }
}

fn main() -> ExitCode {
    let argumentos: Vec<String> = env::args().skip(1).collect();
    match executar(&argumentos) {
        Ok(()) => ExitCode::SUCCESS,
        Err(mensagem) => {
            eprintln!("erro: {mensagem}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn rom_teste_e_analisavel() {
        let bytes = gerar_rom_teste();
        let rom = ines::analisar(&bytes).unwrap();
        assert_eq!(rom.cabecalho.mapper, 0);
        let descoberta = descobrir::descobrir(&rom).unwrap();
        // RESET + sub-rotina + despachante + RTI alcancaveis. A heuristica
        // deve apontar a tabela, sem seguir as entradas sozinha.
        assert_eq!(descoberta.candidatos_tabela_salto.len(), 1);
        assert!(descoberta
            .funcoes
            .contains(&descobrir::Local { banco: 1, endereco: 0xc020 }));
        assert!(descoberta.saltos_indiretos_nao_resolvidos.is_empty());
        assert!(descoberta.instrucoes.len() >= 15);
    }

    #[test]
    fn construir_gera_gbc_de_verdade() {
        let pasta = std::env::temp_dir().join(format!("nes2gbc-teste-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let entrada = pasta.join("teste.nes");
        let saida = pasta.join("teste.gbc");
        std::fs::write(&entrada, gerar_rom_teste()).unwrap();
        construir(entrada.to_str().unwrap(), saida.to_str().unwrap(), false).unwrap();
        let gbc = std::fs::read(&saida).unwrap();
        assert_eq!(&gbc[0x0134..0x013b], b"NES2GBC");
        assert_eq!(gbc[0x0147], 0x1a, "MBC5 + RAM, sem bateria");
        // Sem sobrescrever, a segunda vez e recusada e o arquivo fica.
        assert!(construir(entrada.to_str().unwrap(), saida.to_str().unwrap(), false).is_err());
        assert_eq!(std::fs::read(&saida).unwrap(), gbc);
        let _ = std::fs::remove_dir_all(&pasta);
    }

    #[test]
    fn endereco_em_varios_formatos() {
        assert_eq!(analisar_endereco("$C000").unwrap(), 0xc000);
        assert_eq!(analisar_endereco("0x8000").unwrap(), 0x8000);
        assert!(analisar_endereco("xyz").is_err());
    }
}
