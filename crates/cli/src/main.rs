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

mod rede_cli;

const VERSAO: &str = "0.6.0";

/// Idioma da CLI: pt-BR padrao, ingles com --idioma en. Cobre ajuda,
/// comando perfil e erros de uso; o relatorio de conversao do nucleo
/// segue em pt-BR nesta etapa (declarado na ajuda em ingles).
/// 0 = pt-BR (padrao), 1 = ingles, 2 = espanhol.
static IDIOMA: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn ingles() -> bool {
    IDIOMA.load(std::sync::atomic::Ordering::Relaxed) == 1
}

fn espanhol() -> bool {
    IDIOMA.load(std::sync::atomic::Ordering::Relaxed) == 2
}

fn uso_en() -> &'static str {
    "nes2gbc 0.6.0 - semantic NES -> Game Boy Color recompiler\n\
     \n\
     USAGE:\n\
     \x20 nes2gbc analisar <rom.nes> [--detalhes]\n\
     \x20 nes2gbc explicar <rom.nes> <address>   (e.g. $C000 or 0xC000)\n\
     \x20 nes2gbc construir <rom.nes> <output.gbc> [--sobrescrever] [--semantica]\n\
     \x20        [--perfil <name|file.perfil>] [--ajuste key=value]...\n\
     \x20 nes2gbc perfil <rom.nes> [--perfil <name|file.perfil>] [--ajuste key=value]...\n\
     \x20 nes2gbc perfil exportar <rom.nes> <output.perfil> [--perfil <name|file.perfil>]\n\
     \x20 nes2gbc versao | ajuda [--idioma en]\n\
     \n\
     PROVEN SCOPE (stage 15, since stage 8): the --semantica path builds an MBC5 .gbc for\n\
     mapper 0/NROM, mapper 2/UxROM (PRG 32-256 KiB, CHR RAM) and mapper\n\
     3/CNROM (PRG 16/32 KiB, CHR ROM 16-64 KiB), validated with our own\n\
     synthetic ROMs and Antarctic Adventure (mapper 0). Mapper 1/MMC1:\n\
     oracle, discovery and IR proven; its .gbc is not generated yet.\n\
     Configuration profiles (stage 9): --perfil picks a built-in profile\n\
     (automatico, generico, mapper-0..3, antarctic-adventure) or a\n\
     .perfil file; --ajuste key=value overrides single decisions. With\n\
     no profile given, output is identical to before. The conversion\n\
     report itself is still in Portuguese in this stage; see\n\
     docs/en/ for English documentation."
}

fn uso_es() -> &'static str {
    "nes2gbc 0.6.0 - recompilador semantico NES -> Game Boy Color\n\
     \n\
     USO:\n\
     \x20 nes2gbc analizar <rom.nes> [--detalhes]  (comandos en portugues)\n\
     \x20 nes2gbc construir <rom.nes> <salida.gbc> [--sobrescrever] [--semantica]\n\
     \x20        [--perfil <nombre|archivo.perfil>] [--ajuste clave=valor]...\n\
     \x20 nes2gbc perfil <rom.nes> [--perfil <nombre|archivo.perfil>]\n\
     \x20 nes2gbc perfil exportar <rom.nes> <salida.perfil>\n\
     \x20 nes2gbc versao | ajuda [--idioma es]\n\
     \n\
     ALCANCE PROBADO (etapa 15, desde la etapa 8): la ruta --semantica genera un .gbc MBC5\n\
     para mapper 0/NROM, mapper 2/UxROM y mapper 3/CNROM; MMC1 aun sin\n\
     .gbc. Perfiles de configuracion (etapa 9): --perfil elige un perfil\n\
     integrado (automatico, generico, mapper-0..3, antarctic-adventure)\n\
     o un archivo .perfil; sin perfil, la salida es identica a la de\n\
     antes. El informe de conversion sigue en portugues en esta etapa;\n\
     ver docs/es/ para la documentacion en espanol."
}

fn uso() -> &'static str {
    "nes2gbc 0.6.0 - recompilador semantico NES -> Game Boy Color\n\
     \n\
     USO:\n\
     \x20 nes2gbc analisar <rom.nes> [--detalhes]\n\
     \x20 nes2gbc explicar <rom.nes> <endereco>   (ex.: $C000 ou 0xC000)\n\
     \x20 nes2gbc construir <rom.nes> <saida.gbc> [--sobrescrever] [--semantica]\n\
     \x20 nes2gbc gerar-rom-teste[-uxrom|-cnrom|-mmc1|-enfase] <saida.nes>\n\
     \x20 nes2gbc rede [treinar|estado|trace <rom.nes> [--perfil <arquivo.perfil>]]\n\
     \x20 nes2gbc rede exportar|importar <rom.nes> <arquivo.perfil>\n\
     \x20 nes2gbc relato registrar <rom.nes> --categoria <chave> --descricao <texto>\n\
     \x20 nes2gbc relato listar <rom.nes> [--perfil <arquivo.perfil>]\n\
     \x20 nes2gbc versao\n\
     \x20 nes2gbc ajuda\n\
     \n\
     ESCOPO PROVADO (etapa 15, desde a etapa 8): caminho --semantica gera .gbc MBC5 para\n\
     mapper 0/NROM, mapper 2/UxROM (PRG 32-256 KiB, CHR RAM) e mapper\n\
     3/CNROM (PRG 16/32 KiB, CHR ROM 16-64 KiB), validado com ROMs\n\
     sinteticas proprias e no Antarctic Adventure (mapper 0). Mapper\n\
     1/MMC1: oraculo, descoberta e IR com diferencial provados; a ROM\n\
     .gbc do MMC1 ainda nao e gerada. Sem --semantica, o tradutor\n\
     antigo opcode a opcode aceita so mapper 0. Outros mappers sao\n\
     recusados com o motivo. Gerar .gbc nao promete jogo perfeito:\n\
     leia o relatorio e docs/faq-limitacoes.md."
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
    // Texto: sequencias imprimiveis fora do codigo descoberto. O rotulo
    // e banco+deslocamento, porque com troca de banco o mesmo endereco
    // de CPU existe em varios bancos.
    let mut textos: Vec<(String, String)> = Vec::new();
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
                        format!("banco {} +${:04X}", comeco / 0x4000, comeco % 0x4000),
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
        "  codigo: {} instrucoes, {} bytes -> SM83 nativo em bancos MBC5 (identidade por banco PRG)",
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
        "  audio: {audio} acessos a APU ($4000-$4017) -> canais do GBC (pulsos, triangulo na wave, ruido); DMC e sweep limitados, ver docs/faq-limitacoes.md"
    );
    println!("  joypad: {joypad} acessos a $4016 -> joypad do GBC amostrado");
    if textos.is_empty() {
        println!("  texto legivel: nenhum trecho ASCII fora do codigo (fonte pode ser tiles, nao texto)");
    } else {
        println!("  texto legivel: {} trecho(s), primeiros:", textos.len());
        for (onde, texto) in textos.iter().take(8) {
            println!("    {onde}: {texto:?}");
        }
    }
}


fn analisar(caminho: &str, detalhes: bool) -> Result<(), String> {
    let rom = ler_rom(caminho)?;
    let cabecalho = &rom.cabecalho;
    println!("{}: {caminho}", if ingles() { "file" } else { "arquivo" });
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
    // Perfil de configuracao detectado (etapa 9): padrao -> mapper
    // -> jogo (CRC32), com a origem de cada decisao.
    println!("{}", perfil::resolver_automatico(&rom).relatorio());
    if cabecalho.bytes_extras > 0 {
        println!("aviso: {} byte(s) extras apos PRG+CHR", cabecalho.bytes_extras);
    }

    if let Err(motivo) = ines::validar_mapper(&rom) {
        println!("RESULTADO: nao suportado - {motivo}");
        return Ok(());
    }
    if cabecalho.mapper == 1 {
        println!(
            "aviso: mapper 1/MMC1 tem oraculo, descoberta e IR provados (etapa 8), mas a ROM .gbc do MMC1 ainda nao e gerada; a analise abaixo e do codigo, nao uma promessa de conversao"
        );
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
        println!(
            "RESULTADO: convertivel sem risco conhecido (mapper {}/{}){}",
            cabecalho.mapper,
            ines::nome_mapper(cabecalho.mapper),
            if cabecalho.mapper == 1 {
                " - mas sem geracao de .gbc do MMC1 nesta etapa"
            } else {
                " pelo caminho --semantica"
            }
        );
    } else if cabecalho.mapper == 1 {
        println!(
            "RESULTADO: analise do MMC1 com risco - {}; e a ROM .gbc do MMC1 ainda nao e gerada nesta etapa.",
            motivos.join("; ")
        );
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
    if matches!(rom.cabecalho.mapper, 1 | 2) && endereco < 0xc000 {
        println!("aviso: no mapper {} o endereco ${endereco:04X} fica em janela comutavel; a instrucao acima e a do banco indicado e outros bancos podem ter codigo diferente no mesmo endereco.", rom.cabecalho.mapper);
    }
    println!("Confira o veredito do comando analisar; a conversao atual e o caminho --semantica.");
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
#[cfg(test)]
fn construir(entrada: &str, saida: &str, sobrescrever: bool) -> Result<(), String> {
    construir_com(entrada, saida, sobrescrever, false, &OpcoesPerfil::default())
}

/// Opcoes de perfil da linha de comando: nome embutido ou arquivo
/// .perfil, mais ajustes manuais chave=valor (maior precedencia).
#[derive(Default)]
struct OpcoesPerfil {
    escolhido: Option<String>,
    ajustes: Vec<String>,
}

impl OpcoesPerfil {
    /// Resolve o perfil final para este ROM, com erro claro em pt-BR
    /// para nome desconhecido, arquivo ilegivel ou ajuste invalido.
    fn resolver(&self, rom: &ines::Rom) -> Result<perfil::Resolvido, String> {
        let mut ajustes = perfil::PerfilParcial::default();
        for ajuste in &self.ajustes {
            let (chave, valor) = ajuste.split_once('=').ok_or_else(|| {
                format!("ajuste invalido: {ajuste} (use --ajuste chave=valor, ex.: --ajuste espelhamento=vertical)")
            })?;
            perfil::aplicar_decisao(&mut ajustes, chave.trim(), valor.trim())
                .map_err(|erro| format!("ajuste {ajuste}: {erro}"))?;
        }
        let tem_ajustes = !self.ajustes.is_empty();
        match &self.escolhido {
            None => Ok(perfil::resolver(
                rom,
                None,
                false,
                tem_ajustes.then_some(&ajustes),
            )),
            Some(nome) if perfil::NOMES_EMBUTIDOS.contains(&nome.as_str()) => {
                let parcial = perfil::parcial_embutido(nome)?;
                let origem = format!("perfil escolhido: {nome}");
                Ok(perfil::resolver(
                    rom,
                    parcial.as_ref().map(|p| (p, origem.as_str())),
                    nome == "generico",
                    tem_ajustes.then_some(&ajustes),
                ))
            }
            Some(caminho) => {
                let texto = fs::read_to_string(caminho).map_err(|erro| {
                    format!(
                        "nao consegui ler o perfil {caminho}: {erro}. Nomes embutidos: {}",
                        perfil::NOMES_EMBUTIDOS.join(", ")
                    )
                })?;
                let parcial = perfil::analisar_texto(&texto)
                    .map_err(|erro| format!("{caminho}: {erro}"))?;
                let origem = format!("arquivo de perfil: {caminho}");
                Ok(perfil::resolver(
                    rom,
                    Some((&parcial, origem.as_str())),
                    false,
                    tem_ajustes.then_some(&ajustes),
                ))
            }
        }
    }
}

/// Mostra o perfil detectado/resolvido de um ROM, sem converter.
fn mostrar_perfil(caminho: &str, opcoes: &OpcoesPerfil) -> Result<(), String> {
    let rom = ler_rom(caminho)?;
    let resolvido = opcoes.resolver(&rom)?;
    println!("{}: {caminho}", if ingles() { "file" } else { "arquivo" });
    println!(
        "mapper {} ({}) | PRG {} KiB | CHR {} KiB | espelhamento do cabecalho: {}",
        rom.cabecalho.mapper,
        ines::nome_mapper(rom.cabecalho.mapper),
        rom.cabecalho.tamanho_prg / 1024,
        rom.cabecalho.tamanho_chr / 1024,
        rom.cabecalho.espelhamento
    );
    println!("{}", resolvido.relatorio());
    println!(
        "{}: {}",
        if ingles() { "effective mirroring" } else { "espelhamento efetivo" },
        resolvido.perfil.espelhamento.resolver(&rom)
    );
    Ok(())
}

/// Exporta o perfil resolvido como arquivo .perfil editavel.
fn exportar_perfil(caminho: &str, saida: &str, opcoes: &OpcoesPerfil) -> Result<(), String> {
    let rom = ler_rom(caminho)?;
    let resolvido = opcoes.resolver(&rom)?;
    fs::write(saida, resolvido.exportar())
        .map_err(|erro| format!("nao consegui escrever {saida}: {erro}"))?;
    println!("perfil exportado para {saida}:");
    println!("{}", resolvido.relatorio());
    Ok(())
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
    opcoes: &OpcoesPerfil,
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
    if !semantica && rom.cabecalho.mapper != 0 {
        return Err(format!(
            "RESULTADO: o tradutor antigo opcode a opcode so aceita mapper 0/NROM; para mapper {} ({}) use --semantica. Nenhum arquivo foi gerado.",
            rom.cabecalho.mapper,
            ines::nome_mapper(rom.cabecalho.mapper)
        ));
    }
    if semantica {
        ines::validar_mapper(&rom).map_err(|motivo| {
            format!("RESULTADO: nao suportado - {motivo}. Nenhum arquivo foi gerado.")
        })?;
        if rom.cabecalho.mapper == 1 {
            return Err(
                "RESULTADO: mapper 1/MMC1 tem oraculo, descoberta e IR provados (etapa 8), mas a ROM .gbc do MMC1 ainda nao e gerada. Nenhum arquivo foi gerado."
                    .to_string(),
            );
        }
    }
    let resolvido = opcoes.resolver(&rom)?;
    let resultado = if semantica {
        let mut oraculo = semantica::oraculo::Oraculo::novo_com_perfil(&rom, &resolvido)
            .map_err(|erro| format!("RESULTADO: oraculo recusou a ROM - {erro}"))?;
        let quadros = resolvido.perfil.quadros_trace;
        oraculo.executar_quadros(quadros, semantica::roteiro_botoes);
        let trace = oraculo.trace().clone();
        let programa = semantica::ir_semantica::elevar(&rom, Some(&trace))
            .map_err(|erro| format!("RESULTADO: elevacao falhou - {erro}"))?;
        gerar::gerar_semantico_com_perfil(&rom, &programa, Some((&trace, quadros)), &resolvido)
            .map_err(|erro| erro.to_string())?
    } else {
        let descoberta = descobrir::descobrir(&rom).map_err(|erro| {
            format!("RESULTADO: nao suportado - {erro}. Nenhum arquivo foi gerado.")
        })?;
        gerar::gerar_com_perfil(&rom, &descoberta, &resolvido)
            .map_err(|erro| erro.to_string())?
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
    let perfil_arquivo = opcoes
        .escolhido
        .as_deref()
        .filter(|nome| nome.ends_with(".perfil"));
    print!(
        "{}",
        rede_cli::problemas_conhecidos_da_rom(entrada, perfil_arquivo)
    );
    println!("saida: {saida}");
    Ok(())
}

fn gerar(caminho: &str) -> Result<(), String> {
    gerar_sintetica(caminho, "nrom")
}

/// ROMs sinteticas proprias da etapa 8: exercitam troca de banco em
/// execucao sem nenhum conteudo de jogo comercial.
fn gerar_sintetica(caminho: &str, tipo: &str) -> Result<(), String> {
    if Path::new(caminho).exists() {
        return Err(format!(
            "{caminho} ja existe; nao sobrescrevo. Escolha outro nome."
        ));
    }
    let (bytes, descricao) = match tipo {
        "uxrom" => (
            semantica::roms_sinteticas::rom_uxrom(),
            "UxROM/mapper 2, PRG 64 KiB em 4 bancos, CHR RAM",
        ),
        "cnrom" => (
            semantica::roms_sinteticas::rom_cnrom(),
            "CNROM/mapper 3, PRG 32 KiB, CHR ROM 32 KiB em 4 bancos",
        ),
        "enfase" => (
            semantica::roms_sinteticas::rom_enfase(),
            "NROM/mapper 0, PRG 32 KiB, CHR ROM 8 KiB, enfase/cinza do $2001 alternando",
        ),
        "mmc1" => (
            semantica::roms_sinteticas::rom_mmc1(),
            "MMC1/mapper 1, PRG 64 KiB, CHR ROM 16 KiB (so oraculo/IR; sem .gbc nesta etapa)",
        ),
        _ => (gerar_rom_teste(), "NROM 32 KiB"),
    };
    fs::write(caminho, bytes)
        .map_err(|erro| format!("nao consegui escrever {caminho}: {erro}"))?;
    println!("ROM sintetica escrita em {caminho} ({descricao}, sem conteudo de jogo)");
    Ok(())
}

/// Treina as frentes do currículo da rede neural (etapa 14) e
/// imprime os números medidos: precisão held-out por família contra
/// a regra determinística, cobertura e precisão acima do limiar de
/// confiança. Corpus sintético gerado no PC; a rede propõe, a prova
/// determinística dispõe — nada aqui entra numa ROM.
fn mostrar_rede() -> Result<(), String> {
    println!("rede neural local - curriculo (etapas 14-15)");
    println!("corpus sintetico deterministico, held-out por familia;");
    println!("a rede propoe, a prova deterministica dispoe.");
    for relatorio in rede_neural::curriculo::relatorios_etapa14() {
        println!(
            "  rede.{}: treino {} held-out {} precisao {:.1}% (regra {:.1}%) cobertura-confianca {:.1}% precisao-aceitos {:.1}%",
            relatorio.frente.nome(),
            relatorio.treino,
            relatorio.held_out,
            relatorio.precisao_held_out * 100.0,
            relatorio.precisao_regra_held_out * 100.0,
            relatorio.cobertura_confianca * 100.0,
            relatorio.precisao_aceitos * 100.0,
        );
    }
    for relatorio in rede_neural::curriculo::relatorios_etapa15_novas() {
        println!(
            "  rede.{}: treino {} held-out {} precisao {:.1}% (regra {:.1}%) cobertura-confianca {:.1}% precisao-aceitos {:.1}%",
            relatorio.frente.nome(),
            relatorio.treino,
            relatorio.held_out,
            relatorio.precisao_held_out * 100.0,
            relatorio.precisao_regra_held_out * 100.0,
            relatorio.cobertura_confianca * 100.0,
            relatorio.precisao_aceitos * 100.0,
        );
    }
    println!("  classificar nao e materializar: frentes novas nao geram codigo nem suporte de mapper");
    println!("  corpus de traces reais: nes2gbc rede trace <rom.nes>");
    println!("  autotreino por ROM: nes2gbc rede treinar <rom.nes> [--perfil <arquivo.perfil>]");
    let padroes = rede_neural::relatorio_classificador_etapa12();
    println!(
        "  padroes (etapa 12): held-out {} precisao {:.1}% (regra {:.1}%)",
        padroes.held_out,
        padroes.precisao_held_out * 100.0,
        padroes.precisao_regra_held_out * 100.0,
    );
    Ok(())
}


/// Comandos `rede`/`relato` da etapa 15 (contrato com a GUI em
/// docs/rede-neural-curriculo.md). Opcoes em ordem livre.
fn executar_rede_relato(argumentos: &[String]) -> Result<(), String> {
    let mut posicionais: Vec<&str> = Vec::new();
    let mut perfil: Option<String> = None;
    let mut quadros: u64 = 1800;
    let mut categoria: Option<String> = None;
    let mut descricao: Option<String> = None;
    let mut momento = String::new();
    let mut anexo: Option<String> = None;
    let mut i = 0;
    while i < argumentos.len() {
        let arg = argumentos[i].as_str();
        let mut valor = |nome: &str| -> Result<String, String> {
            i += 1;
            argumentos
                .get(i)
                .cloned()
                .ok_or_else(|| format!("{nome} pede um valor"))
        };
        match arg {
            "--perfil" => perfil = Some(valor("--perfil")?),
            "--quadros" => {
                quadros = valor("--quadros")?
                    .parse()
                    .map_err(|_| "--quadros pede um numero de quadros".to_string())?
            }
            "--categoria" => categoria = Some(valor("--categoria")?),
            "--descricao" | "--descrição" => descricao = Some(valor("--descricao")?),
            "--momento" | "--cena" => momento = valor("--momento")?,
            "--anexo" => anexo = Some(valor("--anexo")?),
            outro if outro.starts_with("--") => {
                return Err(format!("opcao desconhecida: {outro}\n\n{}", uso()));
            }
            posicional => posicionais.push(posicional),
        }
        i += 1;
    }
    let perfil_ref = perfil.as_deref();
    let saida = match posicionais.as_slice() {
        ["rede"] => return mostrar_rede(),
        ["rede", "treinar", rom] => rede_cli::comando_rede_treinar(rom, perfil_ref, quadros)?,
        ["rede", "estado", rom] => rede_cli::comando_rede_estado(rom, perfil_ref)?,
        ["rede", "trace", rom] => rede_cli::comando_rede_trace(rom, quadros)?,
        ["rede", "exportar", rom, saida] => rede_cli::comando_rede_exportar(rom, saida)?,
        ["rede", "importar", rom, entrada] => rede_cli::comando_rede_importar(rom, entrada)?,
        ["rede", "frente", rom, nome, valor] => {
            let ligada = match *valor {
                "sim" => true,
                "nao" => false,
                outro => return Err(format!("rede frente pede sim ou nao, veio: {outro}")),
            };
            rede_cli::comando_rede_frente(rom, perfil_ref, nome, ligada)?
        }
        ["relato", "registrar", rom] => rede_cli::comando_relato_registrar(
            rom,
            perfil_ref,
            categoria.as_deref().ok_or("relato registrar pede --categoria <chave>")?,
            descricao.as_deref().ok_or("relato registrar pede --descricao <texto>")?,
            &momento,
            anexo.as_deref(),
        )?,
        ["relato", "listar", rom] => rede_cli::comando_relato_listar(rom, perfil_ref)?,
        ["relato", "estado", rom, id, estado] => rede_cli::comando_relato_estado(
            rom,
            perfil_ref,
            id.parse().map_err(|_| format!("id de relato invalido: {id}"))?,
            estado,
        )?,
        _ => {
            return Err(format!(
                "uso: rede treinar|estado|trace <rom.nes> [--perfil <arquivo.perfil>] | rede exportar|importar <rom.nes> <arquivo.perfil> | relato registrar <rom.nes> --categoria <chave> --descricao <texto> [--momento <texto>] [--anexo <arquivo>] | relato listar <rom.nes>\n\n{}",
                uso()
            ));
        }
    };
    print!("{saida}");
    Ok(())
}

fn executar(argumentos: &[String]) -> Result<(), String> {
    // Comandos com opcoes de perfil: parse flexivel, ordem livre.
    if argumentos.first().map(String::as_str) == Some("construir") {
        let mut posicionais: Vec<&str> = Vec::new();
        let mut sobrescrever = false;
        let mut semantica = false;
        let mut opcoes = OpcoesPerfil::default();
        let mut i = 1;
        while i < argumentos.len() {
            match argumentos[i].as_str() {
                "--sobrescrever" => sobrescrever = true,
                "--semantica" => semantica = true,
                "--perfil" => {
                    i += 1;
                    opcoes.escolhido = Some(
                        argumentos
                            .get(i)
                            .ok_or("--perfil pede um nome ou arquivo .perfil")?
                            .clone(),
                    );
                }
                "--ajuste" => {
                    i += 1;
                    opcoes.ajustes.push(
                        argumentos
                            .get(i)
                            .ok_or("--ajuste pede chave=valor")?
                            .clone(),
                    );
                }
                outro if outro.starts_with("--") => {
                    return Err(format!("opcao desconhecida: {outro}\n\n{}", uso()));
                }
                posicional => posicionais.push(posicional),
            }
            i += 1;
        }
        return match posicionais.as_slice() {
            [entrada, saida] => construir_com(entrada, saida, sobrescrever, semantica, &opcoes),
            _ => Err(format!(
                "construir pede <rom.nes> <saida.gbc>\n\n{}",
                uso()
            )),
        };
    }
    if argumentos.first().map(String::as_str) == Some("perfil") {
        let mut posicionais: Vec<&str> = Vec::new();
        let mut opcoes = OpcoesPerfil::default();
        let mut i = 1;
        while i < argumentos.len() {
            match argumentos[i].as_str() {
                "--perfil" => {
                    i += 1;
                    opcoes.escolhido = Some(
                        argumentos
                            .get(i)
                            .ok_or("--perfil pede um nome ou arquivo .perfil")?
                            .clone(),
                    );
                }
                "--ajuste" => {
                    i += 1;
                    opcoes.ajustes.push(
                        argumentos
                            .get(i)
                            .ok_or("--ajuste pede chave=valor")?
                            .clone(),
                    );
                }
                outro if outro.starts_with("--") => {
                    return Err(format!("opcao desconhecida: {outro}\n\n{}", uso()));
                }
                posicional => posicionais.push(posicional),
            }
            i += 1;
        }
        return match posicionais.as_slice() {
            [caminho] => mostrar_perfil(caminho, &opcoes),
            ["exportar", caminho, saida] => exportar_perfil(caminho, saida, &opcoes),
            _ => Err(format!(
                "perfil pede <rom.nes> ou exportar <rom.nes> <saida.perfil>\n\n{}",
                uso()
            )),
        };
    }
    if argumentos.first().map(String::as_str) == Some("rede")
        || argumentos.first().map(String::as_str) == Some("relato")
    {
        return executar_rede_relato(argumentos);
    }
    match argumentos {
        [] => {
            println!("{}", if ingles() { uso_en() } else if espanhol() { uso_es() } else { uso() });
            Ok(())
        }
        [comando] if comando == "versao" || comando == "--versao" || comando == "-V" => {
            println!("nes2gbc {VERSAO}");
            Ok(())
        }
        [comando] if comando == "ajuda" || comando == "--help" || comando == "-h" => {
            println!("{}", if ingles() { uso_en() } else if espanhol() { uso_es() } else { uso() });
            Ok(())
        }
        [comando] if comando == "rede" => mostrar_rede(),
        [comando, caminho] if comando == "analisar" => analisar(caminho, false),
        [comando, caminho, opcao] if comando == "analisar" && opcao == "--detalhes" => {
            analisar(caminho, true)
        }
        [comando, caminho, endereco] if comando == "explicar" => explicar(caminho, endereco),
        [comando, caminho] if comando == "gerar-rom-teste" => gerar(caminho),
        [comando, caminho] if comando == "gerar-rom-teste-uxrom" => {
            gerar_sintetica(caminho, "uxrom")
        }
        [comando, caminho] if comando == "gerar-rom-teste-cnrom" => {
            gerar_sintetica(caminho, "cnrom")
        }
        [comando, caminho] if comando == "gerar-rom-teste-mmc1" => {
            gerar_sintetica(caminho, "mmc1")
        }
        [comando, caminho] if comando == "gerar-rom-teste-enfase" => {
            gerar_sintetica(caminho, "enfase")
        }
        _ => Err(format!("comando nao reconhecido.\n\n{}", uso())),
    }
}

fn main() -> ExitCode {
    let mut argumentos: Vec<String> = Vec::new();
    let mut iterador = env::args().skip(1);
    while let Some(argumento) = iterador.next() {
        if argumento == "--idioma" {
            match iterador.next().as_deref() {
                Some("en") => IDIOMA.store(1, std::sync::atomic::Ordering::Relaxed),
                Some("es") => IDIOMA.store(2, std::sync::atomic::Ordering::Relaxed),
                Some("pt") | Some("pt-br") | Some("pt-BR") => {}
                outro => {
                    eprintln!(
                        "erro: --idioma aceita pt, en ou es, veio: {}",
                        outro.unwrap_or("(nada)")
                    );
                    return ExitCode::FAILURE;
                }
            }
        } else {
            argumentos.push(argumento);
        }
    }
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
