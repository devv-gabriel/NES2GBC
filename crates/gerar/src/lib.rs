//! Geracao do ROM .gbc: backend SM83, runtime e layout MBC5.
//!
//! Layout multi-banco: banco 0 = runtime + despachante, bancos 1.. =
//! codigo traduzido (quantos forem precisos, com trampolins entre
//! bancos), depois PRG do NES, CHR e a tabela do despachante (5 bytes
//! por instrucao, em bancos proprios). E assim que um jogo de 16 KiB de
//! PRG, cuja traducao passa de um banco, cabe no MBC5.

mod estado;
mod montador;
mod runtime;
mod traduzir;

use std::collections::BTreeMap;
use std::fmt;

use descobrir::{Descoberta, Local};
use ines::Rom;
use montador::Montador;
use runtime::ConfigRuntime;
use traduzir::Contexto;

#[derive(Debug)]
pub struct ResultadoGeracao {
    pub rom_gbc: Vec<u8>,
    pub relatorio: String,
    pub instrucoes_traduzidas: usize,
    pub tamanho_codigo: usize,
}

#[derive(Debug)]
pub enum Erro {
    CodigoGrandeDemais { tamanho: usize, limite: usize },
    RuntimeGrandeDemais { tamanho: usize },
    Montagem(String),
    SemInstrucoes,
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CodigoGrandeDemais { tamanho, limite } => write!(
                f,
                "codigo traduzido tem {tamanho} bytes e passa do limite de {limite} \
                 mesmo com layout multi-banco"
            ),
            Self::RuntimeGrandeDemais { tamanho } => {
                write!(f, "runtime + tabela tem {tamanho} bytes e nao cabe no banco 0")
            }
            Self::Montagem(mensagem) => write!(f, "erro de montagem SM83: {mensagem}"),
            Self::SemInstrucoes => write!(f, "nenhuma instrucao descoberta para traduzir"),
        }
    }
}

impl std::error::Error for Erro {}

const LOGO_NINTENDO: [u8; 48] = [
    0xce, 0xed, 0x66, 0x66, 0xcc, 0x0d, 0x00, 0x0b, 0x03, 0x73, 0x00, 0x83,
    0x00, 0x0c, 0x00, 0x0d, 0x00, 0x08, 0x11, 0x1f, 0x88, 0x89, 0x00, 0x0e,
    0xdc, 0xcc, 0x6e, 0xe6, 0xdd, 0xdd, 0xd9, 0x99, 0xbb, 0xbb, 0x67, 0x63,
    0x6e, 0x0e, 0xec, 0xcc, 0xdd, 0xdc, 0x99, 0x9f, 0xbb, 0xb9, 0x33, 0x3e,
];

fn vetor(rom: &Rom, indice: usize) -> u16 {
    let base = rom.prg.len() - 6 + indice * 2;
    u16::from_le_bytes([rom.prg[base], rom.prg[base + 1]])
}

pub fn gerar(rom: &Rom, descoberta: &Descoberta) -> Result<ResultadoGeracao, Erro> {
    if descoberta.instrucoes.is_empty() {
        return Err(Erro::SemInstrucoes);
    }
    let instrucoes_ir = ir::baixar(descoberta);
    let quantidade = instrucoes_ir.len();

    // Cair direto: a proxima instrucao da lista e a seguinte no NES.
    // (Confirmado de novo depois da atribuicao de bancos.)
    let cair_direto: Vec<bool> = (0..quantidade)
        .map(|indice| {
            indice + 1 < quantidade
                && instrucoes_ir[indice + 1].local.banco == instrucoes_ir[indice].local.banco
                && instrucoes_ir[indice + 1].local.endereco
                    == instrucoes_ir[indice].local.endereco.wrapping_add(
                        instrucoes_ir[indice].original.tamanho as u16,
                    )
        })
        .collect();

    // Passagem de medida com tamanhos maximos (salto entre bancos e sem
    // cair direto): o tamanho real de cada instrucao nunca passa disso,
    // entao o empacotamento por bancos fica seguro.
    let mapa_maximo: BTreeMap<Local, (u8, u16)> = instrucoes_ir
        .iter()
        .map(|instrucao| (instrucao.local, (250u8, 0x4000u16)))
        .collect();
    // Runtime provisorio so para conhecer os rotulos na medida; o tamanho
    // e os rotulos nao dependem dos numeros de banco (sao imediatos).
    let config_provisoria = ConfigRuntime {
        vetor_reset: vetor(rom, 1),
        vetor_nmi: vetor(rom, 0),
        vetor_irq: vetor(rom, 2),
        espelhamento: rom.cabecalho.espelhamento,
        tem_chr: !rom.chr.is_empty(),
        quantidade_instrucoes: quantidade as u16,
        banco_prg0: 2,
        banco_prg1: 3,
        banco_chr: 4,
        banco_tabela: 5,
    };
    let (_, rotulos_provisorios) =
        runtime::montar_runtime(config_provisoria).map_err(Erro::Montagem)?;
    let ctx_maximo = Contexto {
        mapa: mapa_maximo,
        banco_atual: 1,
        cair_direto: false,
        runtime: rotulos_provisorios,
        vetor_irq: vetor(rom, 2),
    };
    let mut tamanhos_maximos = Vec::with_capacity(quantidade);
    for instrucao in &instrucoes_ir {
        let mut medidor = Montador::novo(0x4000);
        traduzir::traduzir(&mut medidor, &ctx_maximo, instrucao);
        tamanhos_maximos.push(medidor.bytes.len());
    }

    // Empacota as instrucoes em bancos de codigo a partir do banco 1,
    // mantendo a ordem do NES (localidade: cair direto continua valendo).
    let mut banco_da_instrucao = vec![0u8; quantidade];
    let mut bancos_codigo = 1usize;
    let mut usado_no_banco = 0usize;
    for indice in 0..quantidade {
        if usado_no_banco > 0 && usado_no_banco + tamanhos_maximos[indice] > 16 * 1024 {
            bancos_codigo += 1;
            usado_no_banco = 0;
        }
        banco_da_instrucao[indice] = bancos_codigo as u8; // banco 0 e o runtime
        usado_no_banco += tamanhos_maximos[indice];
    }
    // Cair direto so vale dentro do mesmo banco de codigo.
    let cair_direto: Vec<bool> = (0..quantidade)
        .map(|indice| {
            cair_direto[indice]
                && banco_da_instrucao[indice + 1] == banco_da_instrucao[indice]
        })
        .collect();

    let banco_prg0 = (1 + bancos_codigo) as u8;
    let banco_prg1 = banco_prg0 + 1;
    let banco_chr = banco_prg1 + 1;
    let bancos_chr = rom.chr.len().div_ceil(16 * 1024).max(1);
    let banco_tabela = banco_chr + bancos_chr as u8;
    let bancos_tabela = quantidade.div_ceil(3276).max(1);
    if banco_tabela as usize + bancos_tabela > 250 {
        return Err(Erro::CodigoGrandeDemais {
            tamanho: tamanhos_maximos.iter().sum(),
            limite: 250 * 16 * 1024,
        });
    }

    let config = ConfigRuntime {
        vetor_reset: vetor(rom, 1),
        vetor_nmi: vetor(rom, 0),
        vetor_irq: vetor(rom, 2),
        espelhamento: rom.cabecalho.espelhamento,
        tem_chr: !rom.chr.is_empty(),
        quantidade_instrucoes: quantidade as u16,
        banco_prg0,
        banco_prg1,
        banco_chr,
        banco_tabela,
    };
    let (runtime_bytes, rotulos) =
        runtime::montar_runtime(config).map_err(Erro::Montagem)?;
    if 0x0150 + runtime_bytes.len() > 0x4000 {
        return Err(Erro::RuntimeGrandeDemais {
            tamanho: runtime_bytes.len(),
        });
    }

    // Mede com bancos reais (endereco dummy) para obter tamanhos exatos,
    // atribui enderecos e gera de verdade.
    let mapa_bancos: BTreeMap<Local, (u8, u16)> = instrucoes_ir
        .iter()
        .enumerate()
        .map(|(indice, instrucao)| {
            (instrucao.local, (banco_da_instrucao[indice], 0x4000u16))
        })
        .collect();
    let mut tamanhos = Vec::with_capacity(quantidade);
    for (indice, instrucao) in instrucoes_ir.iter().enumerate() {
        let ctx = Contexto {
            mapa: mapa_bancos.clone(),
            banco_atual: banco_da_instrucao[indice],
            cair_direto: cair_direto[indice],
            runtime: rotulos.clone(),
            vetor_irq: config.vetor_irq,
        };
        let mut medidor = Montador::novo(0x4000);
        traduzir::traduzir(&mut medidor, &ctx, instrucao);
        tamanhos.push(medidor.bytes.len());
    }
    let mut enderecos = vec![0u16; quantidade];
    let mut cursor_por_banco = vec![0x4000u16; bancos_codigo + 1];
    for indice in 0..quantidade {
        let banco = banco_da_instrucao[indice] as usize;
        enderecos[indice] = cursor_por_banco[banco];
        cursor_por_banco[banco] += tamanhos[indice] as u16;
    }
    let mapa: BTreeMap<Local, (u8, u16)> = instrucoes_ir
        .iter()
        .enumerate()
        .map(|(indice, instrucao)| {
            (
                instrucao.local,
                (banco_da_instrucao[indice], enderecos[indice]),
            )
        })
        .collect();
    let tamanho_codigo: usize = tamanhos.iter().sum();
    let mut codigo_por_banco: Vec<Vec<u8>> = vec![Vec::new(); bancos_codigo + 1];
    for (indice, instrucao) in instrucoes_ir.iter().enumerate() {
        let ctx = Contexto {
            mapa: mapa.clone(),
            banco_atual: banco_da_instrucao[indice],
            cair_direto: cair_direto[indice],
            runtime: rotulos.clone(),
            vetor_irq: config.vetor_irq,
        };
        let mut montador = Montador::novo(enderecos[indice]);
        traduzir::traduzir(&mut montador, &ctx, instrucao);
        let (bytes, _) = montador.finalizar().map_err(Erro::Montagem)?;
        debug_assert_eq!(bytes.len(), tamanhos[indice]);
        codigo_por_banco[banco_da_instrucao[indice] as usize].extend_from_slice(&bytes);
    }

    // Bancos: 0 runtime, 1.. codigo, PRG, CHR, tabela. Total potencia de 2.
    let bancos_necessarios = banco_tabela as usize + bancos_tabela;
    let bancos = bancos_necessarios.next_power_of_two().max(8);
    let mut rom_gbc = vec![0u8; bancos * 16 * 1024];

    // Cabecalho GBC.
    rom_gbc[0x0100] = 0x00; // NOP
    rom_gbc[0x0101] = 0xc3; // JP $0150
    rom_gbc[0x0102] = 0x50;
    rom_gbc[0x0103] = 0x01;
    rom_gbc[0x0104..0x0134].copy_from_slice(&LOGO_NINTENDO);
    rom_gbc[0x0134..0x0134 + 7].copy_from_slice(b"NES2GBC");
    rom_gbc[0x0143] = 0x80; // compativel com GBC (usa recursos dele)
    rom_gbc[0x0147] = 0x1b; // MBC5 + RAM + bateria
    rom_gbc[0x0148] = match bancos {
        8 => 2,   // 128 KiB
        16 => 3,  // 256 KiB
        32 => 4,  // 512 KiB
        64 => 5,  // 1 MiB
        128 => 6, // 2 MiB
        _ => 7,
    };
    rom_gbc[0x0149] = 2; // 8 KiB de RAM externa (SRAM do NES)
    rom_gbc[0x014a] = 1; // destino nao-japones
    rom_gbc[0x014c] = 0; // versao
    let rotina_vblank = *rotulos
        .get("rotina_vblank")
        .expect("runtime define rotina_vblank");
    rom_gbc[0x0040] = 0xc3;
    rom_gbc[0x0041..0x0043].copy_from_slice(&rotina_vblank.to_le_bytes());
    for vetor_interrupcao in [0x0048usize, 0x0050, 0x0058, 0x0060] {
        rom_gbc[vetor_interrupcao] = 0xd9; // RETI
    }
    // Runtime e codigo traduzido.
    rom_gbc[0x0150..0x0150 + runtime_bytes.len()].copy_from_slice(&runtime_bytes);
    for banco in 1..=bancos_codigo {
        let inicio_banco = banco * 16 * 1024;
        let bytes = &codigo_por_banco[banco];
        rom_gbc[inicio_banco..inicio_banco + bytes.len()].copy_from_slice(bytes);
    }
    // PRG: banco_prg0 = $8000, banco_prg1 = $C000 (espelho se 16 KiB).
    let prg0 = &rom.prg[..16 * 1024];
    let prg1 = if rom.prg.len() >= 32 * 1024 {
        &rom.prg[16 * 1024..32 * 1024]
    } else {
        prg0
    };
    let pos_prg0 = banco_prg0 as usize * 16 * 1024;
    rom_gbc[pos_prg0..pos_prg0 + 16 * 1024].copy_from_slice(prg0);
    let pos_prg1 = banco_prg1 as usize * 16 * 1024;
    rom_gbc[pos_prg1..pos_prg1 + 16 * 1024].copy_from_slice(prg1);
    // CHR.
    if !rom.chr.is_empty() {
        let pos_chr = banco_chr as usize * 16 * 1024;
        rom_gbc[pos_chr..pos_chr + rom.chr.len()].copy_from_slice(&rom.chr);
    }
    // Tabela do despachante: 5 bytes por instrucao.
    for (indice, instrucao) in instrucoes_ir.iter().enumerate() {
        let banco = banco_tabela as usize + indice / 3276;
        let posicao = banco * 16 * 1024 + (indice % 3276) * 5;
        rom_gbc[posicao..posicao + 2]
            .copy_from_slice(&instrucao.local.endereco.to_le_bytes());
        rom_gbc[posicao + 2..posicao + 4]
            .copy_from_slice(&enderecos[indice].to_le_bytes());
        rom_gbc[posicao + 4] = banco_da_instrucao[indice];
    }
    // Checksums do cabecalho e global.
    let mut checksum_cabecalho: u8 = 0;
    for &byte in &rom_gbc[0x0134..=0x014c] {
        checksum_cabecalho = checksum_cabecalho.wrapping_sub(byte).wrapping_sub(1);
    }
    rom_gbc[0x014d] = checksum_cabecalho;
    let mut checksum_global: u16 = 0;
    for (indice, &byte) in rom_gbc.iter().enumerate() {
        if indice != 0x014e && indice != 0x014f {
            checksum_global = checksum_global.wrapping_add(byte as u16);
        }
    }
    rom_gbc[0x014e..0x0150].copy_from_slice(&checksum_global.to_be_bytes());

    let expansao = tamanho_codigo as f64 / descoberta.bytes_codigo.len().max(1) as f64;
    let mut relatorio = format!(
        "ROM .gbc gerado: {} KiB, MBC5, {} instrucoes traduzidas em {} banco(s) de codigo, \
         codigo SM83 de {} bytes (expansao de {:.1}x sobre os {} bytes de codigo do NES)",
        rom_gbc.len() / 1024,
        instrucoes_ir.len(),
        bancos_codigo,
        tamanho_codigo,
        expansao,
        descoberta.bytes_codigo.len()
    );
    if !descoberta.saltos_indiretos_nao_resolvidos.is_empty() {
        relatorio.push_str(&format!(
            "\naviso: {} salto(s) indireto(s) nao resolvido(s) vao pelo despachante; \
             se o destino nao foi descoberto, o ROM para de forma visivel",
            descoberta.saltos_indiretos_nao_resolvidos.len()
        ));
    }
    if !descoberta.alvos_fora_da_rom.is_empty() {
        relatorio.push_str(&format!(
            "\naviso: {} alvo(s) fora da ROM (codigo na RAM nao e traduzido nesta versao)",
            descoberta.alvos_fora_da_rom.len()
        ));
    }
    relatorio.push_str(&format!(
        "\ncobertura: {} de {} bytes da PRG classificados como codigo ({:.2}%); \
         blocos: {}; funcoes: {}; conflitos de sobreposicao: {}; \
         candidatos a tabela de salto: {}; avisos da descoberta: {}",
        descoberta.bytes_codigo.len(),
        descoberta.total_prg,
        descoberta.cobertura_percentual(),
        descoberta.blocos.len(),
        descoberta.funcoes.len(),
        descoberta.conflitos_sobreposicao.len(),
        descoberta.candidatos_tabela_salto.len(),
        descoberta.avisos.len()
    ));
    // Veredito explicito: gerar arquivo nao e o mesmo que converter bem.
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
    if !descoberta.candidatos_tabela_salto.is_empty() {
        motivos.push(format!(
            "{} candidato(s) a tabela de salto nao seguidos",
            descoberta.candidatos_tabela_salto.len()
        ));
    }
    if motivos.is_empty() {
        relatorio.push_str("\nRESULTADO: gerado sem risco conhecido");
    } else {
        relatorio.push_str(&format!(
            "\nRESULTADO: gerado COM RISCO - {}. O arquivo existe, mas pode travar, \
             ficar em tela preta/branca ou perder trechos do jogo.",
            motivos.join("; ")
        ));
    }

    Ok(ResultadoGeracao {
        rom_gbc,
        relatorio,
        instrucoes_traduzidas: instrucoes_ir.len(),
        tamanho_codigo,
    })
}
