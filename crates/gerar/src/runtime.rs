// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Runtime SM83 emitido no banco 0 da ROM gerada.
//!
//! Correcao antes de velocidade: o estado do 6502 vive na memoria, cada
//! instrucao traduzida chama `verificar_interrupcao` na fronteira do
//! opcode (onde o endereco do NES e conhecido) e os acessos a memoria
//! passam por `ler_memoria`/`escrever_memoria`, que aplicam o mapa do
//! NES (RAM espelhada, PPU, APU/IO, SRAM e PRG nos bancos MBC5).

use std::collections::BTreeMap;

use ines::Espelhamento;

use crate::estado::*;
use crate::montador::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModoApresentacaoRuntime {
    Comprimida,
    Refluxo,
    Desligada,
}

#[derive(Clone, Copy)]
pub struct CampoRuntime {
    pub linha_relativa: u8,
    pub coluna: u8,
    pub largura: u8,
    pub destino_coluna: u8,
    pub destino_linha: u8,
    pub altura: u8,
}
pub const CAMPO_RUNTIME_VAZIO: CampoRuntime = CampoRuntime {
    linha_relativa: 0,
    coluna: 0,
    largura: 0,
    destino_coluna: 0,
    destino_linha: 0,
    altura: 1,
};

#[derive(Clone, Copy)]
pub struct ConfigRuntime {
    pub vetor_reset: u16,
    pub vetor_nmi: u16,
    pub vetor_irq: u16,
    pub espelhamento: Espelhamento,
    pub tem_chr: bool,
    /// Bitmap (2 padroes x 32 bytes) dos tiles CHR vazios (16 bytes
    /// zerados), calculado na geracao: faixa_layout nao varre a CHR.
    pub chr_tiles_vazios: [u8; 64],
    pub banco_prg0: u8,
    pub banco_prg1: u8,
    pub banco_chr: u8,
    pub banco_tabela: u8,
    /// PRG de 16 KiB copiada para bancos livres da WRAM no boot:
    /// leitura de ROM inline sem trocar o banco do codigo.
    pub prg_16k: bool,
    /// Endereco NES do tick do driver de som desacoplado da logica
    /// (etapa 5), ou 0 quando a analise nao provou o padrao e o tick
    /// continua avancando por quadro de logica, como no original.
    /// Mapper do NES: 0 NROM, 2 UxROM, 3 CNROM (MMC1 nao gera ROM
    /// nesta etapa; o rebaixador recusa antes).
    pub mapper: u16,
    /// Bancos fisicos de PRG de 16 KiB (UxROM: todos armazenados a
    /// partir de banco_prg0; banco_prg1 = ultimo, fixo).
    pub bancos_prg: u8,
    /// Bancos CHR de 8 KiB (CNROM).
    pub bancos_chr_8k: u8,
    /// Banco MBC5 da CHR pre-convertida para o formato GBC (CNROM,
    /// etapa 8): trocar de banco CHR vira GDMA de 8 KiB em vez de
    /// reconverter tile a tile. 0 = sem pre-conversao (NROM/UxROM).
    pub banco_chr_convertida: u8,
    pub tick_audio: u16,
    /// Pagina zero do contador de duracao do canal triangulo do
    /// driver (o unico estado do driver que a logica le), para o
    /// latch de fim de tick. So vale com tick_audio != 0.
    pub contador_triangulo: u8,
    /// Teto da fila de NMI (perfil: desempenho.teto_fila_nmi).
    /// Resolvido no PC; na ROM e so o imediato do CP.
    pub teto_fila_nmi: u8,
    /// Teto de ticks de audio pendentes (perfil:
    /// desempenho.teto_ticks_audio).
    pub teto_ticks_audio: u8,
    /// Apresentacao da etapa 12 resolvida no PC.
    pub apresentacao: ModoApresentacaoRuntime,
    pub hud_linha: u8,
    pub logo_linha: u8,
    pub logo_ativo: bool,
    pub hud_campos: [CampoRuntime; 12],
    pub hud_campos_quantidade: u8,
    pub logo_campos: [CampoRuntime; 12],
    pub logo_campos_quantidade: u8,
    pub tile_vazio: u8,
    pub texto_sprite_tiles: [u8; 4],
    pub texto_sprite_destinos: [(u8, u8); 4],
    pub texto_sprite_quantidade: u8,
    pub texto_sprite_atributo: u8,
    /// Tabela NES->RGB555 gerada no PC pela politica de paleta do
    /// perfil (etapa 13); na ROM e constante, custo zero.
    pub paleta_rgb555: [u16; 64],
}

/// Referencia de cor, modelo do LCD, conversao deterministica e
/// rede de cor moram em `rede_neural::cor` (etapa 13): fonte unica
/// para a tabela gerada, o corpus de treino e a porta de prova.

fn politica_cor(politica: perfil::PoliticaPaleta) -> rede_neural::cor::PoliticaCor {
    match politica {
        perfil::PoliticaPaleta::VivaLcd => rede_neural::cor::PoliticaCor::VivaLcd,
        perfil::PoliticaPaleta::Fiel => rede_neural::cor::PoliticaCor::Fiel,
        perfil::PoliticaPaleta::Legada => rede_neural::cor::PoliticaCor::Legada,
    }
}

/// Tabela NES->RGB555 da politica de paleta, gerada no PC (constante
/// na ROM, custo zero em jogo). Formato do GBC: vermelho nos bits
/// 0-4, verde nos 5-9 e azul nos 10-14, gravado little-endian em
/// BCPS/OCPS (byte baixo primeiro, ver aplicar_paletas).
///
/// Etapa 15 (relato de cor no CGB-001 apos a 13): a conversao
/// deterministica da etapa 13 aplicava a inversa do modelo de
/// lavagem do LCD e cortava cada canal em 0..31; nas cores
/// saturadas o corte desloca o matiz e o brilho ($12 azul puro
/// (0,0,31) com dE 27,4 no LCD simulado, $29 verde-limao (22,31,0)
/// com dE 39,8). A tabela gerada agora refina cada indice pelo
/// otimo perceptual da busca local (`melhor_candidato`, o mesmo
/// alvo do corpus da rede de cor): nenhum indice piora no modelo
/// declarado e o dE medio cai (viva-lcd 9,94 -> 8,69 nas 64 cores;
/// nos 10 indices do Antarctic, 10,1 -> 8,5). Continua sendo
/// constante gerada no PC: custo zero na ROM.
///
/// Com `usar_rede` (`desempenho.rede_neural = sim`) e politica nao
/// legada, treina a rede de cor no PC e passa as sugestoes pela
/// porta de prova; depois a tabela final fica, indice a indice,
/// com o menor erro exato entre o refinamento deterministico e a
/// sugestao aprovada da rede (a rede pode sugerir fora da vizinhanca
/// da busca). Devolve tambem a linha de relatorio com os numeros
/// medidos. Padrao do perfil: rede desligada (o refinamento ja
/// alcanca o otimo da busca; a rede so entra onde provar ganho).
pub fn tabela_paleta(
    politica: perfil::PoliticaPaleta,
    usar_rede: bool,
) -> ([u16; 64], Option<String>) {
    let politica = politica_cor(politica);
    if politica == rede_neural::cor::PoliticaCor::Legada {
        return (rede_neural::cor::tabela_deterministica(politica), None);
    }
    let mut tabela = [0u16; 64];
    for indice in 0..64u8 {
        tabela[indice as usize] =
            rede_neural::cor::melhor_candidato(indice, politica, 0).0;
    }
    if !usar_rede {
        return (tabela, None);
    }
    use std::sync::OnceLock;
    static REDE: OnceLock<(rede_neural::cor::RedeCor, rede_neural::cor::RelatorioRedeCor)> =
        OnceLock::new();
    let (rede, treino) = REDE.get_or_init(|| {
        let corpus = rede_neural::cor::gerar_corpus_cor();
        rede_neural::cor::RedeCor::treinar(&corpus, 200, 13)
    });
    let (sugerida, porta) = rede_neural::cor::aplicar_porta(rede, politica);
    let mut aceitas_refinamento = 0usize;
    let mut erro_refinamento = 0.0f64;
    let mut erro_final = 0.0f64;
    for indice in 0..64u8 {
        let erro_atual = rede_neural::cor::erro_cor(indice, tabela[indice as usize], politica, 0);
        let erro_sugerido =
            rede_neural::cor::erro_cor(indice, sugerida[indice as usize], politica, 0);
        erro_refinamento += erro_atual;
        if erro_sugerido < erro_atual {
            tabela[indice as usize] = sugerida[indice as usize];
            aceitas_refinamento += 1;
            erro_final += erro_sugerido;
        } else {
            erro_final += erro_atual;
        }
    }
    let relatorio = format!(
        "rede de cor (desempenho.rede_neural = sim): corpus 3072, treino {}, held-out {} ({} epocas);          dE medio held-out rede {:.2} contra deterministica {:.2} (otimo da busca {:.2}),          rede vence em {:.1}% do held-out; porta de prova {}: {}/64 sugestoes aceitas contra a          deterministica simples (dE medio {:.2} -> {:.2}); contra o refinamento pelo otimo da busca          (etapa 15, dE medio {:.2}) a rede venceu em {}/64 indices, tabela final dE medio {:.2}.          Sugestao sem ganho exato foi descartada.",
        treino.treino,
        treino.held_out,
        treino.epocas,
        treino.erro_rede_held_out,
        treino.erro_deterministico_held_out,
        treino.erro_otimo_held_out,
        treino.fracao_vitorias_held_out * 100.0,
        politica.nome(),
        porta.aceitas,
        porta.erro_medio_antes,
        porta.erro_medio_depois,
        erro_refinamento / 64.0,
        aceitas_refinamento,
        erro_final / 64.0,
    );
    (tabela, Some(relatorio))
}

/// Tiles vazios da primeira CHR de 8 KiB (a que faixa_render usa
/// via banco_chr): bit t do padrao p = tile t todo zerado.
pub fn tiles_vazios_chr(chr: &[u8]) -> [u8; 64] {
    let mut mapa = [0u8; 64];
    for padrao in 0..2usize {
        for tile in 0..256usize {
            let base = padrao * 4096 + tile * 16;
            if base + 16 <= chr.len() && chr[base..base + 16].iter().all(|b| *b == 0) {
                mapa[padrao * 32 + tile / 8] |= 1 << (tile % 8);
            }
        }
    }
    mapa
}

pub fn montar_runtime(config: ConfigRuntime) -> Result<(Vec<u8>, BTreeMap<String, u16>), String> {
    let mut m = Montador::novo(0x0150);
    montar_inicio(&mut m, config);
    montar_verificar_interrupcao(&mut m, config);
    montar_despachante(&mut m, config);
    montar_pilha_e_flags(&mut m);
    montar_memoria(&mut m, config);
    montar_ppu(&mut m, config);
    montar_lote_vram(&mut m, config);
    montar_lote_ram(&mut m);
    montar_video(&mut m, config);
    montar_joypad(&mut m);

    // A tabela do despachante vive em bancos proprios (5 bytes por
    // instrucao: endereco NES, endereco GBC, banco), preenchida pelo
    // layout. Jogos grandes tem milhares de instrucoes; a tabela nao
    // caberia no banco 0 junto do runtime.
    m.rotulo("paleta_rgb555");
    for cor in config.paleta_rgb555 {
        m.palavra(cor);
    }
    // Tabelas pequenas no vao ate o alinhamento de 256 da tabela
    // seguinte (etapa 11): 72 bytes que nao pagam pagina propria.
    m.rotulo("mascara_bit");
    for i in 0..8u8 { m.byte(1 << i); }
    m.rotulo("faixa_tiles_vazios");
    for b in config.chr_tiles_vazios { m.byte(b); }
    // Compressao horizontal 256->160 da faixa (HUD/logo): cada tile
    // fonte de 8 px vira 5 px. Por plano, a maioria ponderada da area
    // de cada pixel de destino equivale a amostrar os pixels fonte
    // 0, 2, 3, 5, 7 (os intervalos de destino sao [0,1.6), [1.6,3.2),
    // [3.2,4.8), [4.8,6.4), [6.4,8); o pixel central empata entre
    // os fonte 3 e 4 e fica com o 3, como a maioria de area). Tabela: byte do plano -> 5 bits no baixo.
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        // Refluxo (etapa 12): sem tabelas de compressao; tabelas de
        // campos detectados no PC e rotulos ficticios para o codigo
        // comprimido morto que continua no banco 0.
        m.rotulo("refluxo_campos_hud");
        for campo in config.hud_campos.iter().take(config.hud_campos_quantidade as usize) {
            for byte in [campo.linha_relativa, campo.coluna, campo.largura, campo.destino_coluna, campo.destino_linha, campo.altura] {
                m.byte(byte);
            }
        }
        m.rotulo("refluxo_campos_logo");
        for campo in config.logo_campos.iter().take(config.logo_campos_quantidade as usize) {
            for byte in [campo.linha_relativa, campo.coluna, campo.largura, campo.destino_coluna, campo.destino_linha, campo.altura] {
                m.byte(byte);
            }
        }
        m.rotulo("compressao_5bits");
        for t in 0..7 {
            m.rotulo(&format!("compressao_28_tile{t}"));
        }
        m.byte(0);
    } else {
    while m.aqui() % 256 != 0 {
        m.nop();
    }
    m.rotulo("compressao_5bits");
    for byte in 0..=255u16 {
        let bit = |pixel: u16| ((byte >> (7 - pixel)) & 1) as u8;
        let comprimido = (bit(0) << 4)
            | (bit(2) << 3)
            | (bit(3) << 2)
            | (bit(5) << 1)
            | bit(7);
        m.byte(comprimido);
    }
    // Compressao 28 tiles -> 20 (etapa 5): descartadas ate 4
    // colunas de tile vazias, sobram 224 px para 160 (razao 7:5).
    // A maioria de area por pixel de destino e a amostragem do
    // pixel fonte dominante do intervalo (peso >= metade), como
    // na compressao 256->160: destino dx amostra a fonte
    // floor((dx+0,5)*7/5). Por grupo de 7 tiles fonte (56 px ->
    // 40 px), o byte do tile t contribui um pedaco de bits
    // amostrados; 7 tabelas de 256 (byte -> pedaco, bits na ordem
    // dos destinos, alinhados a esquerda no pedaco).
    for t in 0..7usize {
        while m.aqui() % 256 != 0 {
            m.nop();
        }
        m.rotulo(&format!("compressao_28_tile{t}"));
        // Pixels fonte do tile t que algum destino amostra, em ordem.
        let amostrados: Vec<usize> = (0..40usize)
            .map(|dx| (dx * 7 + 3) / 5) // floor((dx+0,5)*1,4)
            .filter(|fonte| fonte / 8 == t)
            .map(|fonte| fonte % 8)
            .collect();
        for byte in 0..=255u16 {
            let mut pedaco = 0u8;
            for (i, pixel) in amostrados.iter().enumerate() {
                let bit = ((byte >> (7 - pixel)) & 1) as u8;
                pedaco |= bit << (7 - i);
            }
            m.byte(pedaco);
        }
    }
    }
    // Tabela N/Z alinhada em 256: indice = resultado, valor = bits
    // N (bit7) e Z (bit1) do P do 6502. Flags por tabela custam
    // ~68 ciclos contra ~110 da sequencia com desvios.
    while m.aqui() % 256 != 0 {
        m.nop();
    }
    m.rotulo("tabela_nz");
    for valor in 0..=255u8 {
        let mut bits = 0u8;
        if valor & 0x80 != 0 { bits |= 0x80; }
        if valor == 0 { bits |= 0x02; }
        m.byte(bits);
    }
    // Atributo de sprite NES -> GBC calculado inline em aplicar_oam
    // (etapa 11): a tabela de 256 bytes nao cabia mais no banco 0
    // com faixa/OAM incrementais, e a conversao agora e pulada
    // quando a OAM nao muda.
    m.finalizar()
}

fn montar_inicio(m: &mut Montador, config: ConfigRuntime) {
    m.rotulo("inicio");
    m.di();
    m.ld_sp_imm(0xfffe);
    // Modo de velocidade dupla do GBC.
    m.ldh_a_imm(0x4d);
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_NZ, "inicio_ja_duplo");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x4d);
    m.stop();
    m.rotulo("inicio_ja_duplo");
    // Banco do codigo traduzido e RAM externa ligada (SRAM do NES).
    m.ld_r_imm(REG_A, BANCO_CODIGO_ROM);
    m.ld_mem_a(0x2000);
    m.ld_mem_a(BANCO_CODIGO);
    m.ld_r_imm(REG_A, 0x0a);
    m.ld_mem_a(0x0000);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70); // WRAM banco 1 em $D000
    // Espera VBlank e desliga a LCD para limpar a VRAM.
    m.rotulo("inicio_espera_vblank");
    m.ldh_a_imm(0x44);
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_C, "inicio_espera_vblank");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x40);
    // Limpa WRAM $C000-$DFFF (RAM do NES + estado + sombreados).
    m.ld_hl_imm(0xc000);
    m.ld_bc_imm(0x2000);
    limpar(m, "inicio_limpa_wram");
    // Limpa VRAM bancos 0 e 1.
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ld_hl_imm(0x8000);
    m.ld_bc_imm(0x2000);
    limpar(m, "inicio_limpa_vram0");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x4f);
    m.ld_hl_imm(0x8000);
    m.ld_bc_imm(0x2000);
    limpar(m, "inicio_limpa_vram1");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    // Limpa OAM.
    m.ld_hl_imm(0xfe00);
    m.ld_bc_imm(0x00a0);
    limpar(m, "inicio_limpa_oam");
    // A limpeza da WRAM apagou o banco do codigo; restaura.
    m.ld_r_imm(REG_A, BANCO_CODIGO_ROM);
    m.ld_mem_a(BANCO_CODIGO);
    m.ld_mem_a(0x2000);
    // Estado inicial do 6502 apos RESET.
    m.xor_r(REG_A);
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8); // HRAM nao e limpa acima
    m.ldh_imm_a((SPRITE0_CONDICAO & 0xff) as u8);
    m.ldh_imm_a((PPU_ESTADO & 0xff) as u8);
    m.ldh_imm_a((PPU_ALTERNANCIA & 0xff) as u8);
    m.ldh_imm_a((SPRITE0_LEITURAS & 0xff) as u8);
    m.ldh_imm_a((SPRITE0_LIMIAR & 0xff) as u8);
    m.ldh_imm_a((MASCARA_LIGADA & 0xff) as u8);
    m.ldh_imm_a((MASCARA_EFETIVA & 0xff) as u8);
    m.ldh_imm_a((FAIXA_LINHA & 0xff) as u8);
    m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
    m.ld_mem_a(ESTADO_A);
    m.ld_mem_a(ESTADO_X);
    m.ld_mem_a(ESTADO_Y);
    m.ld_r_imm(REG_A, 0xfd);
    m.ld_mem_a(ESTADO_S);
    m.ld_r_imm(REG_A, 0x24);
    m.ld_mem_a(ESTADO_P);
    m.ld_r_imm(REG_A, 0x1d); // estrutural+atributos+paleta+oam
    m.ld_mem_a(VIDEO_SUJO);
    // Etapa 5: primeira apresentacao transfere janela e paletas
    // inteiras; os demais flags novos nascem zerados da limpeza.
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(JANELA_BUFFER_SUJO);
    m.ld_r_imm(REG_A, 0xff);
    for i in 0..4u16 {
        m.ld_mem_a(PALETA_SUJA_MASK + i);
    }
    // Ultima apresentacao "ha muito tempo": o skip de preparacao
    // (desempenho) nao pode pular a primeira apresentacao do boot.
    m.ld_r_imm(REG_A, 0xfc);
    m.ld_mem_a(VIDEO_ULTIMO_VBLANK);
    m.ld_r_imm(REG_A, 0xff);
    m.ld_mem_a(JANELA_X0_ANTERIOR); // janela incremental: primeira copia e completa
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.ld_r_imm(REG_A, 0x7f); // conteudo: todas as linhas + atributo
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_OPACO_FORCA); // opaco inteiro na 1a faixa
    // Caches da faixa no banco 4 nascem lixo no hardware (a
    // limpeza da WRAM so alcanca o banco 1 em $D000): invalida a
    // assinatura do cache de fonte e o padrao de cada grupo, para
    // a primeira faixa nunca acertar cache por coincidencia.
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_r_imm(REG_A, 0xff);
    for i in 0..3u16 {
        m.ld_mem_a(FAIXA_CACHE + 120 + i);
    }
    m.ld_hl_imm(FAIXA_GRUPO_CACHE + 7);
    m.ld_r_imm(REG_B, 12);
    m.rotulo("inicio_invalida_grupos");
    m.ld_r_r(REG_HL, REG_A);
    for _ in 0..8 {
        m.inc_hl();
    }
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "inicio_invalida_grupos");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ld_r_imm(REG_A, 0xff);
    m.ld_mem_a(SPRITE0_Y_CACHE);
    // OAM incremental: buffer invalido no boot (a WRAM fixa foi
    // limpa, mas os bancos 3/4 nao; cache novo nao confia em lixo).
    m.ld_mem_a(OAM_ASSINATURA);
    // Paleta sombra toda preta ($0F) ate o jogo escrever a dele.
    m.ld_hl_imm(PALETA);
    m.ld_r_imm(REG_B, 32);
    m.rotulo("inicio_paleta");
    m.ld_r_imm(REG_A, 0x0f);
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "inicio_paleta");
    if config.tem_chr {
        m.call_rotulo("converter_chr");
    }
    if config.prg_16k {
        // Copia a PRG de 16 KiB para os bancos 1,5,6,7 da WRAM
        // (2 nametables, 3 atributos, 4 faixa comprimida do HUD/
        // titulo; o banco 1 em $D000 nao tinha uso e e o banco que
        // todo o runtime restaura no FF70). Leitura de ROM no
        // codigo traduzido vira ldh FF70 + ld (hl) inline, sem call
        // nem troca do banco MBC5 do codigo sob o PC.
        m.ld_r_imm(REG_A, config.banco_prg0);
        m.ld_mem_a(0x2000);
        m.ld_hl_imm(0x4000);
        for trecho in 0..4u8 {
            m.ld_r_imm(REG_A, if trecho == 0 { 1 } else { 4 + trecho });
            m.ldh_imm_a(0x70);
            m.ld_de_imm(0xd000);
            m.ld_bc_imm(512); // 512 voltas de 8 bytes = 4 KiB
            let rotulo = format!("inicio_copia_prg{trecho}");
            m.rotulo(&rotulo);
            for _ in 0..8 {
                m.ld_a_hl_mais();
                m.ld_de_a();
                m.inc_de();
            }
            m.dec_bc();
            m.ld_r_r(REG_A, REG_B);
            m.or_r(REG_C);
            m.jp_cond_rotulo(COND_NZ, &rotulo);
        }
        m.ld_r_imm(REG_A, 1);
        m.ldh_imm_a(0x70);
        m.ld_a_mem(BANCO_CODIGO);
        m.ld_mem_a(0x2000);
    }
    // Rotina de OAM DMA em HRAM: durante o DMA a CPU so acessa HRAM,
    // entao disparar FF46 e continuar executando da ROM e incorreto
    // no hardware (emuladores toleram). Bytes: ld a,$CD; ldh ($46),a;
    // ld a,40; dec a; jr nz,-3; ret (espera os 160 ciclos do DMA).
    m.ld_hl_imm(DMA_OAM_HRAM);
    for byte in [0x3e, (OAM_BUFFER_GBC >> 8) as u8, 0xe0, 0x46, 0x3e, 40, 0x3d, 0x20, 0xfd, 0xc9] {
        m.ld_r_imm(REG_A, byte);
        m.ld_hl_mais_a();
    }
    // Som ligado uma vez: master, volume maximo, todos os canais
    // nos dois lados, sweep do CH1 desligado e wave RAM triangular
    // do CH3 (escrita com NR30=0, depois DAC ligado). As notas so
    // mexem nos registradores do canal (aplicar_apu).
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x26); // NR52: APU ligada
    m.ld_r_imm(REG_A, 0x77);
    m.ldh_imm_a(0x24); // NR50
    m.ld_r_imm(REG_A, 0xff);
    m.ldh_imm_a(0x25); // NR51: CH1-CH4 nos dois lados
    m.xor_r(REG_A);
    m.ldh_imm_a(0x10); // NR10: sweep desligado
    m.ldh_imm_a(0x1a); // NR30=0 para escrever a wave RAM
    m.ld_hl_imm(0xff30);
    for byte in [0xfeu8, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32, 0x10,
                 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef] {
        m.ld_r_imm(REG_A, byte);
        m.ld_hl_mais_a();
    }
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x1a); // NR30: DAC do triangulo ligado
    // LCD ligada, BG com tiles em $8000 e mapa em $9800.
    m.ld_r_imm(REG_A, 0x91);
    m.ldh_imm_a(0x40);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x42);
    m.ldh_imm_a(0x43);
    // Faixa comprimida: a Window do GBC cobre de WY ate o fim da
    // tela, nao e uma faixa. A interrupcao STAT de coincidencia
    // LYC=24 desliga a Window apos as 3 linhas da faixa
    // (rotina_stat_hud) e o VBlank religa se a faixa estiver ativa.
    // Sem isso, o resto do mapa $9C00 (vazio) esconderia a pista
    // inteira. As 3 linhas dao respiro ao conteudo denso de 2
    // linhas: no HUD a linha fonte 5 (vazia) fica abaixo da segunda
    // linha de texto, que com 16 px encostava no cenario e parecia
    // cortada; no logo a linha fonte 9 (vazia) fica acima, sem o
    // topo das letras colado na borda da tela.
    m.ld_r_imm(REG_A, 24);
    m.ldh_imm_a(0x45); // LYC = 24 (fim da faixa de 3 tiles)
    m.ld_r_imm(REG_A, 0x40);
    m.ldh_imm_a(0x41); // STAT: interrupcao so na coincidencia LYC
    m.xor_r(REG_A);
    m.ldh_imm_a(0x0f); // IF = 0
    m.ld_r_imm(REG_A, 0x03);
    m.ld_mem_a(0xffff); // IE = VBlank + STAT
    m.ei();
    // Estado residente (0.5.4): B=A, C=X, D=Y, E=P sempre que codigo
    // traduzido executa. Inicializar aqui, depois de converter_chr e
    // da limpeza, que usam BC/DE como rascunho. As copias ESTADO_*
    // na HRAM sao so diagnostico.
    m.ld_r_imm(REG_B, 0);
    m.ld_r_imm(REG_C, 0);
    m.ld_r_imm(REG_D, 0);
    m.ld_r_imm(REG_E, 0x24);
    m.ld_hl_imm(config.vetor_reset);
    m.jp_rotulo("despachar");

    // Conversao da CHR ROM: plano 0/plano 1 do NES viram bytes
    // intercalados do GBC. Metade 0 -> VRAM banco 0, metade 1 -> banco 1.
    m.rotulo("converter_chr");
    if config.banco_chr_convertida != 0 {
        // CNROM: CHR ja convertida na geracao; GDMA de cada metade
        // de 4 KiB para o banco VRAM correspondente. Origem no banco
        // MBC5 banco_chr_convertida + (banco_chr_8k >> 1), em $4000
        // (par) ou $6000 (impar); metade 1 fica +$1000.
        m.ld_a_mem(MAPPER_BANCO_CHR);
        m.srl_r(REG_A);
        m.add_a_imm(config.banco_chr_convertida);
        m.ld_mem_a(0x2000);
        m.ld_a_mem(MAPPER_BANCO_CHR);
        m.and_imm(1);
        m.jp_cond_rotulo(COND_Z, "converter_chr_gdma_par");
        m.ld_r_imm(REG_B, 0x60);
        m.jp_rotulo("converter_chr_gdma");
        m.rotulo("converter_chr_gdma_par");
        m.ld_r_imm(REG_B, 0x40);
        m.rotulo("converter_chr_gdma");
        // B = byte alto da origem da metade 0. GDMA transfere no
        // maximo 128 blocos de 16 B (HDMA5 bit7=0, bits0-6 =
        // blocos-1): cada metade de 4 KiB vai em duas transferencias
        // de 2 KiB.
        for banco_vram in 0..2u8 {
            m.ld_r_imm(REG_A, banco_vram);
            m.ldh_imm_a(0x4f); // VBK
            for trecho in 0..2u8 {
                m.ld_r_r(REG_A, REG_B);
                if trecho == 1 {
                    m.add_a_imm(0x08);
                }
                m.ldh_imm_a(0x51); // HDMA1 origem alto
                m.xor_r(REG_A);
                m.ldh_imm_a(0x52); // HDMA2 origem baixo
                m.ld_r_imm(REG_A, 0x80 + trecho * 0x08);
                m.ldh_imm_a(0x53); // HDMA3 destino alto
                m.xor_r(REG_A);
                m.ldh_imm_a(0x54); // HDMA4 destino baixo
                m.ld_r_imm(REG_A, 0x7f);
                m.ldh_imm_a(0x55); // GDMA: 128 blocos = 2 KiB
            }
            if banco_vram == 0 {
                m.ld_r_r(REG_A, REG_B);
                m.add_a_imm(0x10);
                m.ld_r_r(REG_B, REG_A);
            }
        }
        m.xor_r(REG_A);
        m.ldh_imm_a(0x4f);
        m.ld_a_mem(BANCO_CODIGO);
        m.ld_mem_a(0x2000);
        m.ret();
    }
    // Etapa 8: o banco CHR de 8 KiB corrente (CNROM) mora em
    // MAPPER_BANCO_CHR; dois bancos de 8 KiB por banco MBC5 de
    // 16 KiB, origem $4000 (par) ou $6000 (impar). No NROM o estado
    // e sempre 0 e o caminho e o mesmo de antes.
    m.ld_a_mem(MAPPER_BANCO_CHR);
    m.srl_r(REG_A);
    m.add_a_imm(config.banco_chr);
    m.ld_mem_a(0x2000);
    m.ld_a_mem(MAPPER_BANCO_CHR);
    m.and_imm(1);
    m.jp_cond_rotulo(COND_Z, "converter_chr_par");
    m.ld_r_imm(REG_B, 0);
    m.ld_de_imm(0x6000);
    m.call_rotulo("converter_metade_chr");
    m.ld_r_imm(REG_B, 1);
    m.ld_de_imm(0x7000);
    m.call_rotulo("converter_metade_chr");
    m.jp_rotulo("converter_chr_fim");
    m.rotulo("converter_chr_par");
    m.ld_r_imm(REG_B, 0);
    m.ld_de_imm(0x4000);
    m.call_rotulo("converter_metade_chr");
    m.ld_r_imm(REG_B, 1);
    m.ld_de_imm(0x5000);
    m.call_rotulo("converter_metade_chr");
    m.rotulo("converter_chr_fim");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ld_a_mem(BANCO_CODIGO);
    m.ld_mem_a(0x2000);
    m.ret();

    // Entrada: B = banco VRAM, DE = origem (256 tiles de 16 bytes).
    m.rotulo("converter_metade_chr");
    m.ld_r_r(REG_A, REG_B);
    m.ldh_imm_a(0x4f);
    m.ld_hl_imm(0x8000);
    m.ld_r_imm(REG_C, 0); // 256 tiles (wrap)
    m.rotulo("chr_tile");
    m.ld_r_imm(REG_B, 8);
    m.rotulo("chr_linha");
    m.ld_a_de();
    m.ld_hl_mais_a();
    m.push_de();
    m.ld_r_r(REG_A, REG_E);
    m.add_a_imm(8);
    m.ld_r_r(REG_E, REG_A);
    m.jp_cond_rotulo(COND_NC, "chr_sem_carry");
    m.inc_de();
    // inc de acima somou 1 ao DE ja avancado; corrigimos abaixo.
    m.dec_de();
    m.inc_r(REG_D);
    m.rotulo("chr_sem_carry");
    m.ld_a_de();
    m.ld_hl_mais_a();
    m.pop_de();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "chr_linha");
    // DE esta em tile+8; avanca para o proximo tile (+8).
    m.ld_r_r(REG_A, REG_E);
    m.add_a_imm(8);
    m.ld_r_r(REG_E, REG_A);
    m.jp_cond_rotulo(COND_NC, "chr_tile_sem_carry");
    m.inc_r(REG_D);
    m.rotulo("chr_tile_sem_carry");
    m.dec_r(REG_C);
    m.jp_cond_rotulo(COND_NZ, "chr_tile");
    m.ret();
}

fn limpar(m: &mut Montador, rotulo: &str) {
    // HL = destino, BC = quantidade. A precisa ser 0 na entrada.
    m.rotulo(rotulo);
    m.xor_r(REG_A);
    m.ld_hl_mais_a();
    m.dec_bc();
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_C);
    m.jp_cond_rotulo(COND_NZ, rotulo);
    m.xor_r(REG_A);
}

fn montar_verificar_interrupcao(m: &mut Montador, config: ConfigRuntime) {
    // Chamado na fronteira de cada opcode traduzido, com HL = endereco
    // atual do NES. Se o VBlank chegou, aplica o video e, se o jogo
    // ligou o NMI ($2000 bit7), entra no manipulador como o hardware:
    // empilha PC e P, seta I e salta pelo vetor.
    m.rotulo("verificar_interrupcao");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0x3f); // bits6-7 sao do tick de audio
    m.ret_cond(COND_Z);
    // Contador, nao booleano: VBlanks que passam durante aplicar_video
    // nao coalescem; sao entregues um a um (catch-up), sem perder
    // quadros de logica/musica silenciosamente.
    // Dentro do manipulador nao se aplica video nem se entrega outro
    // NMI: as escritas em $2007 acumulam no sombra e a apresentacao
    // acontece uma vez, apos o RTI. Aplicar a cada fronteira dentro
    // do manipulador prendia o jogo na inicializacao (uma espera de
    // VBlank por escrita).
    m.ld_a_mem(EM_NMI);
    m.or_r(REG_A);
    m.ret_cond(COND_NZ);
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.call_rotulo("aplicar_video");
    m.call_rotulo("amostrar_joypad");
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    // (aplicar_video ja retorna cedo se nada sujou)
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_Z, "nmi_descarta");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(EM_NMI);
    m.jp_rotulo("nmi_entra");
    m.rotulo("nmi_descarta");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0xc0); // descarta a contagem, preserva o tick
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    m.ret();
    m.rotulo("nmi_entra");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.dec_r(REG_A);
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    // Descarta o endereco de retorno nativo: o retorno e pelo RTI.
    // add sp,2 em vez de pop: BC guarda A/X residentes.
    m.add_sp_imm(2);
    // Snapshot da pilha nativa (etapa 11): o RTI restaura PROF/SP,
    // reconciliando quadros abandonados por PLA/PLA/RTS/TXS dentro
    // do manipulador (vazamento que matava o soak).
    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
    m.ld_mem_a(PROF_NMI);
    m.ld_mem_sp(SP_NMI);
    // Empilha PC (HL) e P (E) inline (etapa 7): tres call
    // empilhar_a com push/pop custavam ~500 T por quadro.
    m.ld_r_r(REG_A, REG_H);
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_L);
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    m.ld_a_mem(ESTADO_S);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0xc1);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.ld_hl_menos_a();
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.ld_hl_menos_a();
    m.ld_r_r(REG_A, REG_E); // P residente
    m.ld_r_r(REG_HL, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.dec_r(REG_A);
    m.ld_mem_a(ESTADO_S);
    m.set_r(2, REG_E); // I = 1
    m.ld_hl_imm(config.vetor_nmi);
    m.jp_rotulo("despachar");

    // Vetor de VBlank do GBC aponta para ca (preenchido no layout).
    // Salva os bancos WRAM/VRAM: o GDMA da apresentacao troca os
    // dois e o codigo interrompido (copia da janela, renderizacao
    // da faixa) continua assumindo o banco que selecionou.
    m.rotulo("rotina_vblank");
    m.push_af();
    m.push_bc(); // B/C = A/X residentes; a ISR usa B/C cedo (etapa 5)
    m.ldh_a_imm(0x70);
    m.push_af();
    // TEMP2/TEMP3 sao rascunho do despachante (banco e destino GBC
    // entre a leitura da tabela e o salto) e a apresentacao de
    // paletas usa TEMP2: interromper o despachante aqui trocava o
    // banco do codigo pelo byte baixo da paleta ($30) e o jogo
    // saltava para lixo. Salva os dois rascunhos.
    m.ld_a_mem(TEMP2);
    m.push_af();
    m.ld_a_mem(TEMP3);
    m.push_af();
    m.ld_a_mem(EM_NMI);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_para_fila");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0x3f);
    m.cp_imm(config.teto_fila_nmi);
    m.jp_cond_rotulo(COND_NC, "vblank_contador_cheio");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.inc_r(REG_A); // contagem < teto: nao alcanca os bits do tick
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    m.jp_rotulo("vblank_contador_cheio");
    m.rotulo("vblank_para_fila");
    m.ld_a_mem(NMI_FILA);
    m.cp_imm(config.teto_fila_nmi);
    m.jp_cond_rotulo(COND_NC, "vblank_contador_cheio");
    m.inc_r(REG_A);
    m.ld_mem_a(NMI_FILA);
    m.rotulo("vblank_contador_cheio");
    m.ld_a_mem(VBLANK_TOTAL);
    m.inc_r(REG_A);
    m.ld_mem_a(VBLANK_TOTAL);
    if config.tick_audio != 0 {
        // Tick de audio na taxa fixa da tela (etapa 5): cada VBlank
        // enfileira um tick do driver, entregue depois na fronteira
        // de cabeca de laco (nunca daqui, no meio de um opcode
        // rebaixado). So enfileira quando o original tickaria: NMI
        // ligado pelo jogo ou ja dentro do manipulador (o jogo
        // desliga o bit7 de $2000 dentro dele). Teto 3: sob carga
        // extrema o andamento escorrega em vez de rajada de
        // catch-up roubando a logica. So A: BC/DE guardam o estado
        // residente do codigo interrompido, nao salvos neste ponto.
        m.ld_a_mem(EM_NMI);
        m.or_r(REG_A);
        m.jp_cond_rotulo(COND_NZ, "vblank_tick_enfileira");
        m.ld_a_mem(PPU_CTRL);
        m.bit_r(7, REG_A);
        m.jp_cond_rotulo(COND_Z, "vblank_tick_pronto");
        m.rotulo("vblank_tick_enfileira");
        // So A: BC/DE guardam o estado residente do codigo
        // interrompido e nao estao salvos neste ponto da IRQ.
        m.ld_a_mem(TICKS_AUDIO_PENDENTES);
        m.cp_imm(config.teto_ticks_audio);
        m.jp_cond_rotulo(COND_NC, "vblank_tick_pronto");
        m.inc_r(REG_A);
        m.ld_mem_a(TICKS_AUDIO_PENDENTES);
        m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
        m.or_imm(0x80); // tick devido: a fronteira entrega
        m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
        m.rotulo("vblank_tick_pronto");
    }
    m.ld_r_imm(REG_A, 0x80);
    m.ld_mem_a(PPU_ESTADO); // vblank setado, sprite 0 limpo
    m.xor_r(REG_A);
    m.ld_mem_a(SPRITE0_LEITURAS);
    // Renderizacao desligada de verdade ou so a fase do split? Se o
    // jogo ligou BG/sprites em algum momento desde o ultimo VBlank,
    // a apresentacao continua usando a mascara ligada; so apos 3
    // VBlanks sem ligar e que apagamos a tela (carregamento).
    m.ld_a_mem(MASCARA_LIGOU);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_ligar_render");
    m.xor_r(REG_A);
    m.ld_mem_a(MASCARA_LIGOU);
    m.ld_mem_a(RENDER_DESLIGADO_VBLANKS);
    m.jp_rotulo("vblank_render_pronto");
    m.rotulo("vblank_sem_ligar_render");
    m.ld_a_mem(RENDER_DESLIGADO_VBLANKS);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NC, "vblank_render_pronto");
    m.inc_r(REG_A);
    m.ld_mem_a(RENDER_DESLIGADO_VBLANKS);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "vblank_render_pronto");
    // Chegou a 3: forca uma apresentacao com backdrop na proxima
    // fronteira de opcode.
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x19);
    m.ld_mem_a(VIDEO_SUJO);
    m.rotulo("vblank_render_pronto");
    // Histerese da faixa em VBlanks: decisao falhando ha 3
    // VBlanks desativa a faixa aqui mesmo, sem depender de nova
    // escrita estrutural (a faixa travada atravessando a troca de
    // cena era a barra preta do mapa ANTARCTICA, mantida
    // indefinidamente pela histerese em decisoes).
    m.ld_a_mem(FAIXA_FALHANDO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_faixa_sem_falha");
    m.ld_a_mem(VBLANK_TOTAL);
    m.ld_r_r(REG_B, REG_A);
    // Etapa 6 (video no CGB-001 real): era APRESENTAR_ORCAMENTO
    // (rascunho 0/1/3 da ISR) no lugar de FAIXA_FALHA_DESDE, que
    // era escrito e nunca lido. A conta dava >=3 em ~253/256
    // VBlanks: a graca de 3 VBlanks nao existia e a primeira
    // decisao falhando (amostragem na fase do split, cuja fase
    // no hardware difere da do PyBoy) matava o HUD na partida
    // inteira, sem faixa preta. Titulo sem split nao falhava.
    m.ld_a_mem(FAIXA_FALHA_DESDE);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.sub_r(REG_C);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_C, "vblank_faixa_sem_falha");
    m.xor_r(REG_A);
    m.ld_mem_a(HUD_ATIVO);
    m.ld_mem_a(FAIXA_TRANSFERIDA);
    m.ld_mem_a(FAIXA_FALHANDO);
    m.ld_mem_a(SPLIT_VALIDO);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.rotulo("vblank_faixa_sem_falha");
    // Window do proximo quadro: so liga se a faixa ja esta na VRAM
    // (FAIXA_TRANSFERIDA) ou se ela transfere garantida nesta ISR
    // (pendente, sem preparacao em curso, apresentacao armada).
    // Ligar antes da transferencia mostrava faixa preta/lixo por
    // 1-3 quadros na troca de cena e quando o preparo era pulado.
    // Render desligado sustentado tambem apaga a faixa. Com faixa:
    // Window ligada, mapa $9C00, tiles com sinal (faixa em $9000)
    // e prioridade mestra do BG (LCDC bit0=0: sprite nenhum vaza
    // sobre a faixa, nem pelos pixels de cor 0). Sem faixa: o
    // contrario. O STAT em LY=24 desfaz os tres bits. IME ainda
    // desligado aqui: o RMW do LCDC e atomico contra o STAT.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_hud");
    m.ld_a_mem(RENDER_DESLIGADO_VBLANKS);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NC, "vblank_sem_hud");
    m.ld_a_mem(FAIXA_TRANSFERIDA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_com_hud");
    m.ld_a_mem(FAIXA_PREPARANDO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_sem_hud");
    m.ld_a_mem(APRESENTAR_PENDENTE);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_hud");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0x0f);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_hud");
    m.rotulo("vblank_com_hud");
    // Posicao da faixa por sabor, reescrita todo VBlank: HUD
    // no topo (WY=0, corte LY=24); logo em WY=16 (corte LY=40)
    // com o Konami do BG acima dela.
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_Z, "vblank_faixa_logo");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4a); // WY = 0
    m.ld_r_imm(REG_A, 24);
    m.ldh_imm_a(0x45); // LYC = 24
    m.jp_rotulo("vblank_faixa_posicao_pronta");
    m.rotulo("vblank_faixa_logo");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x42); // SCY=0: Konami acima da faixa
    m.ld_r_imm(REG_A, 16);
    m.ldh_imm_a(0x4a); // WY = 16
    m.ld_r_imm(REG_A, 16);
    m.ldh_imm_a(0x45); // LYC = 16: STAT comeca a faixa do logo
    m.rotulo("vblank_faixa_posicao_pronta");
    m.ldh_a_imm(0x40);
    m.or_imm(0x60); // Window ligada, mapa $9C00
    // Tiles da faixa sempre em $9000 com sinal (bit4=0), area
    // que a CHR nao usa. No logo, o BG acima da faixa (Konami)
    // precisa bit4=1 (CHR sem sinal no banco 1): o VBlank liga
    // bit4=1 e o STAT em LY=16 volta para bit4=0 so durante a
    // faixa; em LY=40 restaura bit4=1 para copyright/menu.
    // Por $8800 (indices 128-187) a faixa apagava a CHR da
    // pista no banco 0 e a partida virava padrao azul.
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.ld_r_r(REG_A, REG_B);
    m.jp_cond_rotulo(COND_Z, "vblank_faixa_tiles_sem_sinal");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.set_r(4, REG_A); // refluxo: tiles CHR sem sinal
    } else {
        m.res_r(4, REG_A);
    }
    m.jp_rotulo("vblank_faixa_tiles_pronto");
    m.rotulo("vblank_faixa_tiles_sem_sinal");
    m.set_r(4, REG_A);
    m.rotulo("vblank_faixa_tiles_pronto");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        // HUD: bit0=1 para o texto em sprite (km) aparecer sobre a
        // Window; atributos da Window tem prioridade BG. Logo:
        // bit0=0, nenhum sprite vaza sobre o logo.
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(FAIXA_LINHA);
        m.cp_imm(config.logo_linha);
        m.ld_r_r(REG_A, REG_B);
        m.jp_cond_rotulo(COND_Z, "vblank_refluxo_bit0_logo");
        m.set_r(0, REG_A);
        m.jp_rotulo("vblank_refluxo_bit0_pronto");
        m.rotulo("vblank_refluxo_bit0_logo");
        m.res_r(0, REG_A);
        m.rotulo("vblank_refluxo_bit0_pronto");
    } else {
        m.res_r(0, REG_A); // BG sempre sobre sprite na faixa
    }
    m.ldh_imm_a(0x40);
    m.jp_rotulo("vblank_hud_pronto");
    m.rotulo("vblank_sem_hud");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4a); // WY = 0 (sem faixa)
    m.ld_r_imm(REG_A, 24);
    m.ldh_imm_a(0x45); // LYC = 24
    m.ldh_a_imm(0x40);
    m.res_r(5, REG_A);
    m.set_r(4, REG_A);
    m.set_r(0, REG_A);
    m.ldh_imm_a(0x40);
    m.rotulo("vblank_hud_pronto");
    // Apresentacao assincrona preparada pelo aplicar_video, na
    // ordem do prazo do VBlank (4560 dots; GDMA = 32 dots/bloco
    // de 16 bytes, DMA de OAM = 640 dots): OAM e paletas primeiro
    // (escrita de paleta em modo 3 e ignorada sem retry; OAM por
    // ultimo rasgava sprite), depois a faixa (a Window ja esta
    // ligada contando com ela), depois a janela. O GDMA da janela
    // so roda se o buffer mudou (JANELA_BUFFER_SUJO); atributos da
    // janela sao o item adiavel quando faixa+paleta+janela nao
    // cabem no prazo: ficam pendentes para o proximo VBlank em
    // vez de cruzar o modo 3. Preserva BC/DE/HL do codigo
    // interrompido (AF ja esta na pilha). Interrupcoes de volta
    // antes do GDMA: o corte STAT da faixa (LY=24) precisa
    // preemptar esta rotina se a apresentacao atravessar o fim do
    // VBlank; a rotina STAT so toca A (salvo), LCDC e SCX/SCY do
    // split agendado.
    m.ei();
    m.ld_a_mem(APRESENTAR_PENDENTE);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_apresentar");
    m.xor_r(REG_A);
    m.ld_mem_a(APRESENTAR_PENDENTE);
    m.push_bc();
    m.push_de();
    m.push_hl();
    // Orcamento: linhas da faixa pendentes e paleta suja decidem
    // o adiamento (registrado em APRESENTAR_ORCAMENTO, rascunho da
    // ISR: bit0 = adia atributos da janela, bit1 = adia janela).
    m.xor_r(REG_A);
    m.ld_mem_a(APRESENTAR_ORCAMENTO);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0x07);
    m.ld_r_r(REG_B, REG_A); // B = mascara de linhas da faixa
    m.xor_r(REG_A);
    m.ld_r_r(REG_C, REG_A); // C = quantidade de linhas
    for bit in 0..3u8 {
        m.ld_r_r(REG_A, REG_B);
        m.bit_r(bit, REG_A);
        m.jp_cond_rotulo(COND_Z, &format!("vblank_conta_linha{bit}"));
        m.inc_r(REG_C);
        m.rotulo(&format!("vblank_conta_linha{bit}"));
    }
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_orcamento_faixa");
    m.ld_r_imm(REG_C, 0); // sem faixa, nada dela transfere
    m.rotulo("vblank_orcamento_faixa");
    m.ld_a_mem(FAIXA_PREPARANDO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_orcamento_pronto");
    m.ld_r_imm(REG_C, 0); // preparando: faixa nao transfere agora
    m.rotulo("vblank_orcamento_pronto");
    // Paleta suja? (mascara de slots)
    m.xor_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    for i in 0..4u16 {
        m.ld_a_mem(PALETA_SUJA_MASK + i);
        m.or_r(REG_B);
        m.ld_r_r(REG_B, REG_A);
    }
    m.ld_r_r(REG_A, REG_C);
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_NC, "vblank_adia_atributos");
    m.cp_imm(1);
    m.jp_cond_rotulo(COND_C, "vblank_orcamento_fim");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_orcamento_fim");
    m.rotulo("vblank_adia_atributos");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(APRESENTAR_ORCAMENTO);
    m.ld_r_r(REG_A, REG_C);
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_C, "vblank_orcamento_fim");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_orcamento_fim");
    m.ld_r_imm(REG_A, 3); // faixa 2+ linhas + paleta: janela espera 1 quadro
    m.ld_mem_a(APRESENTAR_ORCAMENTO);
    m.rotulo("vblank_orcamento_fim");
    // 1) DMA de OAM.
    m.ld_a_mem(APRESENTAR_BITS);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_oam");
    m.call(DMA_OAM_HRAM);
    m.ld_a_mem(APRESENTAR_BITS);
    m.res_r(4, REG_A);
    m.ld_mem_a(APRESENTAR_BITS);
    m.rotulo("vblank_sem_oam");
    // 2) Faixa: tiles das linhas pendentes e mapa/atributos,
    // so com a preparacao concluida (handshake). Pendente que
    // fica (preparando) rearma a apresentacao no fim.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_faixa_desligada");
    m.ld_a_mem(FAIXA_PREPARANDO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_sem_faixa");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0x0f);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_faixa");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.call_rotulo("transferir_refluxo_gdma");
        m.ld_a_mem(FAIXA_PENDENTE);
        m.and_imm(0xd0);
        m.ld_mem_a(FAIXA_PENDENTE);
        m.jp_rotulo("vblank_faixa_transferida");
    }
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0x07);
    m.jp_cond_rotulo(COND_Z, "vblank_faixa_so_mapa");
    m.call_rotulo("transferir_faixa_tiles_gdma");
    m.rotulo("vblank_faixa_so_mapa");
    if config.tem_chr || config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.ld_a_mem(FAIXA_PENDENTE);
        m.bit_r(3, REG_A);
        m.jp_cond_rotulo(COND_Z, "vblank_faixa_transferida");
        m.res_r(3, REG_A);
        m.ld_mem_a(FAIXA_PENDENTE);
        m.xor_r(REG_A);
        m.call_rotulo("transferir_hud_gdma");
        m.ld_r_imm(REG_A, 1);
        m.call_rotulo("transferir_hud_gdma");
    } else {
        m.xor_r(REG_A);
        m.call_rotulo("transferir_hud_gdma");
        m.ld_r_imm(REG_A, 1);
        m.call_rotulo("transferir_hud_gdma");
        m.ld_a_mem(FAIXA_PENDENTE);
        m.and_imm(0xf0);
        m.ld_mem_a(FAIXA_PENDENTE);
    }
    m.rotulo("vblank_faixa_transferida");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_TRANSFERIDA);
    m.ld_a_mem(APRESENTAR_BITS);
    m.res_r(5, REG_A);
    m.ld_mem_a(APRESENTAR_BITS);
    m.jp_rotulo("vblank_sem_faixa");
    m.rotulo("vblank_faixa_desligada");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_TRANSFERIDA);
    m.ld_a_mem(APRESENTAR_BITS);
    m.res_r(5, REG_A);
    m.ld_mem_a(APRESENTAR_BITS);
    m.rotulo("vblank_sem_faixa");
    // 3) Paletas: so os slots sujos (depois da faixa, cuja
    // Window ja esta ligada contando com a transferencia; a
    // paleta para sozinha se o LY sair do VBlank e a mascara
    // restante rearma a apresentacao).
    m.ld_a_mem(APRESENTAR_BITS);
    m.bit_r(3, REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_paletas");
    m.xor_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    for i in 0..4u16 {
        m.ld_a_mem(PALETA_SUJA_MASK + i);
        m.or_r(REG_B);
        m.ld_r_r(REG_B, REG_A);
    }
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_paletas");
    m.rotulo("vblank_paletas");
    m.call_rotulo("aplicar_paletas");
    m.ld_a_mem(APRESENTAR_BITS);
    m.res_r(3, REG_A);
    m.ld_mem_a(APRESENTAR_BITS);
    m.rotulo("vblank_sem_paletas");
    // 4) Janela: GDMA so se o buffer mudou de verdade.
    m.ld_a_mem(APRESENTAR_ORCAMENTO);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_sem_janela");
    m.ld_a_mem(JANELA_BUFFER_SUJO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_janela");
    m.ldh_a_imm(0x44); // LY: GDMA de 608B precisa caber no VBlank
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_C, "vblank_sem_janela");
    m.cp_imm(152);
    m.jp_cond_rotulo(COND_NC, "vblank_sem_janela");
    m.xor_r(REG_A);
    m.call_rotulo("transferir_janela_gdma");
    m.xor_r(REG_A);
    m.ld_mem_a(JANELA_BUFFER_SUJO);
    m.rotulo("vblank_sem_janela");
    // 5) Atributos da janela (adiavel pelo orcamento).
    m.ld_a_mem(APRESENTAR_BITS);
    m.bit_r(2, REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_sem_atributos");
    m.ld_a_mem(APRESENTAR_ORCAMENTO);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_sem_atributos");
    m.ldh_a_imm(0x44);
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_C, "vblank_sem_atributos");
    m.cp_imm(152);
    m.jp_cond_rotulo(COND_NC, "vblank_sem_atributos");
    m.ld_r_imm(REG_A, 1);
    m.call_rotulo("transferir_janela_gdma");
    m.ld_a_mem(APRESENTAR_BITS);
    m.res_r(2, REG_A);
    m.ld_mem_a(APRESENTAR_BITS);
    m.rotulo("vblank_sem_atributos");
    // Sobrou trabalho adiado ou faixa preparando: rearma para o
    // proximo VBlank em vez de perder a pendencia.
    m.ld_a_mem(APRESENTAR_BITS);
    m.and_imm(0x24); // atributos adiados ou faixa
    m.jp_cond_rotulo(COND_NZ, "vblank_rearma");
    m.xor_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    for i in 0..4u16 {
        m.ld_a_mem(PALETA_SUJA_MASK + i);
        m.or_r(REG_B);
        m.ld_r_r(REG_B, REG_A);
    }
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_rearma");
    m.ld_a_mem(JANELA_BUFFER_SUJO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "vblank_rearma");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "vblank_apresentado");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0x0f);
    m.jp_cond_rotulo(COND_Z, "vblank_apresentado");
    m.rotulo("vblank_rearma");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(APRESENTAR_PENDENTE);
    m.rotulo("vblank_apresentado");
    m.ld_a_mem(APRESENTAR_BITS);
    m.and_imm(0xfc); // bits0-1 sao informativos (estrutural/rolagem)
    m.ld_mem_a(APRESENTAR_BITS);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.rotulo("vblank_sem_apresentar");
    m.pop_af();
    m.ld_mem_a(TEMP3);
    m.pop_af();
    m.ld_mem_a(TEMP2);
    m.pop_af();
    m.ldh_imm_a(0x70);
    m.pop_bc();
    m.pop_af();
    m.reti();

    // Vetor STAT ($0048): LY chegou a 24, fim da faixa comprimida.
    // Desliga a Window, volta os tiles sem sinal e a prioridade
    // normal de sprite, e aplica o split de rolagem agendado
    // (SCX/SCY desejados abaixo da faixa) na fronteira certa do
    // quadro, nao em tempo de logica fora de fase com o LY.
    // So toca em A (salvo), LCDC e SCX/SCY.
    m.rotulo("rotina_stat_hud");
    m.push_af();
    // Logo em LY=16: comeca a faixa; tiles com sinal (bit4=0)
    // so durante ela, Window continua ligada, proximo corte
    // em LY=40.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "stat_corte_faixa");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_NZ, "stat_corte_faixa");
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(if config.apresentacao == ModoApresentacaoRuntime::Refluxo { 48 } else { 40 });
    m.jp_cond_rotulo(COND_NC, "stat_corte_faixa");
    m.ldh_a_imm(0x40);
    if config.apresentacao != ModoApresentacaoRuntime::Refluxo {
        m.res_r(4, REG_A);
    }
    m.res_r(0, REG_A);
    m.ldh_imm_a(0x40);
    m.ld_r_imm(REG_A, if config.apresentacao == ModoApresentacaoRuntime::Refluxo { 48 } else { 40 });
    m.ldh_imm_a(0x45); // LYC = fim da faixa do logo
    m.pop_af();
    m.reti();
    m.rotulo("stat_corte_faixa");
    m.ldh_a_imm(0x40);
    m.res_r(5, REG_A);
    m.set_r(4, REG_A);
    m.set_r(0, REG_A);
    m.ldh_imm_a(0x40);
    // Sob a faixa do logo (LY=40) nao ha split da partida: o
    // BG abaixo da faixa sobe 40 px (SCY=40) para copyright e
    // menu inteiros caberem em 144 px.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "stat_sem_split");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_NZ, "stat_split_partida");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        // Copyright em LY48-63 com SCY32; menu a partir de LY64
        // com SCY40 (sobe 8 px, LEVEL 3 inteiro em 144 px).
        m.ldh_a_imm(0x44);
        m.cp_imm(64);
        m.jp_cond_rotulo(COND_NC, "stat_logo_menu");
        m.ld_r_imm(REG_A, 32);
        m.ldh_imm_a(0x42);
        m.ld_r_imm(REG_A, 64);
        m.ldh_imm_a(0x45);
        m.jp_rotulo("stat_sem_split");
        m.rotulo("stat_logo_menu");
        m.ld_r_imm(REG_A, 40);
        m.ldh_imm_a(0x42);
        m.ld_r_imm(REG_A, 255);
        m.ldh_imm_a(0x45);
        m.jp_rotulo("stat_sem_split");
    }
    m.ld_r_imm(REG_A, 40);
    m.ldh_imm_a(0x42); // SCY
    m.jp_rotulo("stat_sem_split");
    m.rotulo("stat_split_partida");
    m.ld_a_mem(SPLIT_VALIDO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "stat_sem_split");
    m.ld_a_mem(SPLIT_SCX);
    m.ldh_imm_a(0x43);
    m.ld_a_mem(SPLIT_SCY);
    m.ldh_imm_a(0x42);
    m.rotulo("stat_sem_split");
    m.pop_af();
    m.reti();

    // Entrega do tick de audio desacoplado (etapa 5). Entrada por
    // salto (nao call) da fronteira de cabeca de laco, com HL =
    // endereco NES da fronteira: fronteira de instrucao valida, E
    // exato, nunca no meio de opcode/shim/comando do driver. Salva
    // o estado residente BC/DE e o banco WRAM na pilha SM83 (o tick
    // rebaixado usa a pilha de forma balanceada) e entra no driver
    // pelo despachante, sem retorno falso na pilha emulada: o RTS
    // final do tick e remendado no rebaixador para fim_tick_audio.
    m.rotulo("entregar_tick_audio");
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(TICK_RETORNO);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(TICK_RETORNO + 1);
    m.ld_a_mem(TICKS_AUDIO_PENDENTES);
    m.dec_r(REG_A);
    m.ld_mem_a(TICKS_AUDIO_PENDENTES);
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0x3f);
    m.or_imm(0x40); // dentro do tick: fronteira nao entrega nada
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    m.ldh_a_imm(0x70);
    m.push_af();
    m.push_bc();
    m.push_de();
    // Snapshot da pilha nativa do tick (etapa 11): fim_tick_audio
    // restaura PROF/SP antes dos pops, mesmo motivo do NMI.
    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
    m.ld_mem_a(PROF_TICK);
    m.ld_mem_sp(SP_TICK);
    m.ld_hl_imm(config.tick_audio);
    m.jp_rotulo("despachar");
    // Fim do tick: trava o latch se o contador do triangulo chegou
    // a 1 com o canal ativo (a logica amostrando mais devagar que
    // o tick nao pode perder o ==1 que no original era garantido),
    // restaura estado/banco e volta a fronteira pelo despachante,
    // que tambem restaura o banco de codigo.
    m.rotulo("fim_tick_audio");
    if config.tick_audio != 0 {
        m.ld_a_mem(RAM_NES + config.contador_triangulo as u16 + 2);
        m.or_r(REG_A);
        m.jp_cond_rotulo(COND_Z, "fim_tick_sem_latch");
        m.ld_a_mem(RAM_NES + config.contador_triangulo as u16);
        m.cp_imm(1);
        m.jp_cond_rotulo(COND_NZ, "fim_tick_sem_latch");
        m.ld_r_imm(REG_A, 1);
        m.ld_mem_a(LATCH_TRIANGULO);
        m.rotulo("fim_tick_sem_latch");
    }
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0xbf); // sai do tick
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    m.ld_a_mem(TICKS_AUDIO_PENDENTES);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "fim_tick_sem_pendente");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.or_imm(0x80); // ainda ha tick devido: fronteira entrega o proximo
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    m.rotulo("fim_tick_sem_pendente");
    // Reconcilia a pilha nativa com o snapshot da entrega (etapa
    // 11): quadros abandonados dentro do tick nao vazam.
    m.ld_a_mem(PROF_TICK);
    m.ldh_imm_a((PROFUNDIDADE_JSR & 0xff) as u8);
    m.ld_a_mem(SP_TICK);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(SP_TICK + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_sp_hl();
    m.pop_de();
    m.pop_bc();
    m.pop_af();
    m.ldh_imm_a(0x70);
    m.ld_a_mem(TICK_RETORNO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(TICK_RETORNO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.jp_rotulo("despachar");
}

fn montar_despachante(m: &mut Montador, config: ConfigRuntime) {
    // Trampolim entre bancos de codigo: A = banco, HL = destino.
    m.rotulo("trampolim_banco");
    m.ld_mem_a(0x2000);
    m.ld_mem_a(BANCO_CODIGO);
    m.jp_hl();

    // Chamada entre bancos com retorno nativo (etapa 7). Entrada por
    // CALL do JSR rebaixado: A = banco destino, HL = destino, pilha
    // nativa [retorno chamador][retorno-1 do NES], PROFUNDIDADE_JSR
    // ja incrementada. Guarda retorno chamador e banco chamador nas
    // pilhas paralelas indexadas pela profundidade, troca o topo da
    // pilha pelo trampolim de retorno e salta: o RTS da sub-rotina
    // ve o mesmo formato [R][V] do JSR no mesmo banco, confere V e
    // RET cai no trampolim, que restaura banco e continua no
    // chamador. di/ei porque o rascunho e unico: uma interrupcao no
    // meio com JSR entre bancos no manipulador sobrescreveria o
    // destino guardado. A janela e curta (~120 T) e as flags de
    // interrupcao travam, entao nada se perde.
    m.rotulo("chamar_banco");
    m.di();
    m.ld_mem_a(CHAMAR_BANCO_TEMP);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(CHAMAR_DESTINO_TEMP);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(CHAMAR_DESTINO_TEMP + 1);
    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
    m.cp_imm(41);
    m.jp_cond_rotulo(COND_C, "chamar_banco_ok");
    // Profundidade alem das pilhas paralelas: a pilha nativa em HRAM
    // estouraria muito antes; parar visivel em vez de corromper.
    m.rotulo("chamar_banco_estouro");
    m.halt();
    m.jp_rotulo("chamar_banco_estouro");
    m.rotulo("chamar_banco_ok");
    // RETORNO_PILHA_JSR[profundidade] = retorno chamador (topo).
    // O banco chamador vai no quadro nativo do JSR e o RTS o
    // restaura antes de saltar para o trampolim.
    m.pop_hl();
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(CHAMAR_DESTINO_TEMP + 2);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(CHAMAR_DESTINO_TEMP + 3);
    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
    m.add_a_r(REG_A);
    m.add_a_imm((RETORNO_PILHA_JSR & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (RETORNO_PILHA_JSR >> 8) as u8);
    m.ld_a_mem(CHAMAR_DESTINO_TEMP + 2);
    m.ld_hl_mais_a();
    m.ld_a_mem(CHAMAR_DESTINO_TEMP + 3);
    m.ld_r_r(REG_HL, REG_A);
    // Topo da pilha vira o trampolim; troca de banco e salta.
    m.ld_hl_rotulo("retorno_trampolim_banco");
    m.push_hl();
    m.ld_a_mem(CHAMAR_BANCO_TEMP);
    m.ld_mem_a(0x2000);
    m.ldh_imm_a((BANCO_CODIGO & 0xff) as u8);
    m.ld_a_mem(CHAMAR_DESTINO_TEMP);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(CHAMAR_DESTINO_TEMP + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ei();
    m.jp_hl();
    // Retorno do JSR entre bancos: o RTS ja restaurou o banco do
    // chamador e decrementou a profundidade, entao o slot do
    // retorno e profundidade+1.
    // Cauda do RTS nativo (etapa 7): A = banco do chamador,
    // HL = retorno nativo ou trampolim, interrupcoes desligadas.
    m.rotulo("retorno_rts");
    m.ld_mem_a(0x2000);
    m.ldh_imm_a((BANCO_CODIGO & 0xff) as u8);
    m.ei();
    m.jp_hl();
    m.rotulo("retorno_trampolim_banco");
    m.ldh_a_imm((PROFUNDIDADE_JSR & 0xff) as u8);
    m.inc_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm((RETORNO_PILHA_JSR & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (RETORNO_PILHA_JSR >> 8) as u8);
    m.ld_a_hl_mais();
    m.ld_r_r(REG_H, REG_HL);
    m.ld_r_r(REG_L, REG_A);
    m.jp_hl();

    // HL = endereco do NES. Busca linear na tabela (5 bytes por entrada:
    // NES u16, GBC u16, banco), que vive em bancos proprios a partir de
    // config.banco_tabela, 3276 entradas por banco. Nao achou = codigo
    // nao descoberto: paramos de forma visivel em vez de executar lixo.

    // JSR/RTS simples provado (etapa 11): sub-rotina sem pilha,
    // sem truque de RTS e sem salto de cauda usa quadro nativo
    // [retorno][banco chamador][sentinela $FFFF]. Entrada:
    // A = banco destino, HL = destino, pilha [retorno chamador].
    m.rotulo("chamar_simples");
    // di/ei: o rascunho do banco e unico; um VBlank no meio com
    // JSR simples no manipulador sobrescreveria o destino. O
    // destino vai na pilha (quadro [sentinela][banco][destino]
    // [retorno]), sem gravar/recarregar HL nos rascunhos.
    m.di();
    m.ld_mem_a(CHAMAR_BANCO_TEMP);
    m.push_hl(); // destino
    m.ldh_a_imm((BANCO_CODIGO & 0xff) as u8);
    m.push_af(); // banco chamador (A; F rascunho)
    m.ld_hl_imm(0xffff);
    m.push_hl(); // sentinela
    m.ld_a_mem(CHAMAR_BANCO_TEMP);
    m.ld_mem_a(0x2000);
    m.ldh_imm_a((BANCO_CODIGO & 0xff) as u8);
    m.ld_hl_sp_mais(4);
    m.ld_a_hl_mais();
    m.ld_r_r(REG_H, REG_HL);
    m.ld_r_r(REG_L, REG_A);
    m.ei();
    m.jp_hl();
    // RTS simples: pilha [sentinela][banco chamador][retorno].
    // Desempilha o par emulado (S += 2) e volta no banco certo.
    // BC/DE (estado residente) preservados; A/HL rascunho.
    m.rotulo("retorno_simples");
    m.pop_hl(); // sentinela (provada na geracao)
    m.pop_af(); // banco chamador em A
    m.ld_mem_a(0x2000);
    m.ldh_imm_a((BANCO_CODIGO & 0xff) as u8);
    m.ld_a_mem(ESTADO_S);
    m.add_a_imm(2);
    m.ld_mem_a(ESTADO_S);
    m.inc_sp();
    m.inc_sp(); // descarta o destino guardado
    m.pop_hl(); // retorno chamador
    m.jp_hl();
    m.rotulo("despachar");
    // Cache direto de 32 entradas de 5 bytes (tag NES lo/hi, banco,
    // destino GBC lo/hi; banco 0 = vazia), indice (L xor H) & 31.
    // Caminho de acerto enxuto: o endereco NES fica nos TEMP0/TEMP1
    // da HRAM (mortos na fronteira de opcode; o VBlank nao os usa),
    // sem escrever ULTIMO_DESPACHO nem passar por rascunhos na WRAM
    // a cada RTS. TEMP2/TEMP3 o VBlank salva, entao tambem servem.
    m.ld_r_r(REG_A, REG_L);
    m.ldh_imm_a((TEMP0 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_H);
    m.ldh_imm_a((TEMP1 & 0xff) as u8);
    if config.mapper == 2 {
        // UxROM: o mesmo endereco em bancos diferentes e codigo
        // diferente; o cache so-endereco mentiria. Sem cache, a
        // tabela por banco decide (custo declarado da etapa 8).
        m.jp_rotulo("despachar_sem_cache");
    }
    m.xor_r(REG_L);
    m.and_imm(0x1f);
    m.ld_r_r(REG_L, REG_A); // L = indice (o NES esta nos TEMP)
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_L); // A = indice * 5
    m.add_a_imm((DESP_CACHE16 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (DESP_CACHE16 >> 8) as u8);
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.cp_r(REG_HL);
    m.jr_cond_rotulo(COND_NZ, "despachar_cache_errou");
    m.inc_hl();
    m.ldh_a_imm((TEMP1 & 0xff) as u8);
    m.cp_r(REG_HL);
    m.jr_cond_rotulo(COND_NZ, "despachar_cache_errou");
    m.inc_hl();
    m.ld_a_hl_mais(); // banco
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "despachar_cache_errou");
    m.ld_mem_a(0x2000);
    m.ldh_imm_a((BANCO_CODIGO & 0xff) as u8);
    m.ld_a_hl_mais(); // GBC lo
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_HL); // GBC hi
    m.ld_r_r(REG_H, REG_A);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.jp_hl();
    m.rotulo("despachar_cache_errou");
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ldh_a_imm((TEMP1 & 0xff) as u8);
    m.ld_r_r(REG_H, REG_A);
    m.rotulo("despachar_sem_cache");
    // Tabela direta indexada pelo endereco: indice = endereco & $7FFF,
    // entrada de 4 bytes (banco, 0, GBC lo, GBC hi), 4096 entradas por
    // banco da tabela. Banco 0 = nao descoberto (armadilha). A busca
    // linear anterior custava dezenas de milhares de ciclos por salto
    // indireto e o jogo rodava ~27x mais lento que o quadro do GBC.
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_C, "despachar_armadilha_sem_endereco");
    if config.mapper == 2 {
        // Tabela por banco PRG: indice = banco*16K + (endereco &
        // $3FFF) na janela comutavel, bancos_prg*16K + (endereco &
        // $3FFF) na fixa. Banco da tabela = banco_tabela +
        // (indice >> 12) = base + banco*4 + ((H >> 4) & 3).
        m.cp_imm(0xc0);
        m.jp_cond_rotulo(COND_C, "despachar_uxrom_comutavel");
        m.ld_r_imm(REG_A, config.banco_tabela + config.bancos_prg * 4);
        m.jp_rotulo("despachar_uxrom_soma");
        m.rotulo("despachar_uxrom_comutavel");
        m.ld_a_mem(MAPPER_BANCO_PRG);
        m.add_a_r(REG_A);
        m.add_a_r(REG_A);
        m.add_a_imm(config.banco_tabela);
        m.rotulo("despachar_uxrom_soma");
        m.ld_mem_a(DESP_TEMP_BANCO);
        m.ld_r_r(REG_A, REG_H);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.and_imm(0x03);
        m.ld_hl_imm(DESP_TEMP_BANCO);
        m.add_a_r(REG_HL);
        m.ld_mem_a(0x2000);
        m.ldh_a_imm((TEMP0 & 0xff) as u8);
        m.ld_r_r(REG_L, REG_A);
        m.ldh_a_imm((TEMP1 & 0xff) as u8);
        m.ld_r_r(REG_H, REG_A);
    } else {
        // Banco da tabela = banco_tabela + (indice >> 12); indice>>12 = H>>4
        // com H ja sem o bit 15 (endereco >= $8000).
        m.and_imm(0x7f);
        m.ld_r_r(REG_H, REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.add_a_imm(config.banco_tabela);
        m.ld_mem_a(0x2000);
    }
    // HL = $4000 | ((indice & $0FFF) << 2). rascunho dedicado:
    // B/C/D/E guardam o estado residente do 6502.
    m.ld_r_r(REG_A, REG_L);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_mem_a(DESP_TEMP_BANCO); // L' = (L & $3F) << 2 (bits altos saem no carry)
    m.ld_r_r(REG_A, REG_L);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.or_imm(0x40);
    m.ld_mem_a(DESP_TEMP_LO); // $40 | (L >> 6)
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x0f);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_hl_imm(DESP_TEMP_LO);
    m.or_r(REG_HL);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(DESP_TEMP_BANCO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_hl_mais(); // banco do codigo
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "despachar_armadilha_sem_endereco");
    m.ld_mem_a(DESP_TEMP_BANCO); // banco (B guarda o A do 6502)
    m.inc_hl();
    m.ld_a_hl_mais(); // GBC lo (antes de trocar de banco!)
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_HL); // GBC hi
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    if config.mapper == 2 {
        m.jp_rotulo("despachar_final");
    }
    // Preenche a entrada do cache com o destino resolvido.
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ldh_a_imm((TEMP1 & 0xff) as u8);
    m.xor_r(REG_L);
    m.and_imm(0x1f);
    m.ld_r_r(REG_L, REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_L);
    m.add_a_imm((DESP_CACHE16 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (DESP_CACHE16 >> 8) as u8);
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.ld_hl_mais_a();
    m.ldh_a_imm((TEMP1 & 0xff) as u8);
    m.ld_hl_mais_a();
    m.ld_a_mem(DESP_TEMP_BANCO);
    m.ld_hl_mais_a();
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.ld_hl_mais_a();
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.ld_r_r(REG_HL, REG_A);
    m.rotulo("despachar_final");
    m.ld_a_mem(DESP_TEMP_BANCO);
    m.ld_mem_a(0x2000);
    m.ldh_imm_a((BANCO_CODIGO & 0xff) as u8);
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.ld_r_r(REG_H, REG_A);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.jp_hl();
    m.rotulo("despachar_armadilha_sem_endereco");
    // Diagnostico: estado residente vai para as copias na HRAM.
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(ESTADO_A);
    m.ld_r_r(REG_A, REG_C);
    m.ld_mem_a(ESTADO_X);
    m.ld_r_r(REG_A, REG_D);
    m.ld_mem_a(ESTADO_Y);
    m.ld_r_r(REG_A, REG_E);
    m.ld_mem_a(ESTADO_P);
    m.ldh_a_imm((TEMP0 & 0xff) as u8);
    m.ld_mem_a(ARMADILHA_ENDERECO);
    m.ldh_a_imm((TEMP1 & 0xff) as u8);
    m.ld_mem_a(ARMADILHA_ENDERECO + 1);
    m.di();
    // Armadilha visivel de verdade: tela vermelha solida. Se o usuario
    // ve vermelho, o jogo saltou para codigo nao descoberto; se ve
    // cinza/linhas, o defeito e apresentacao, nao despachante.
    m.rotulo("armadilha_espera_vblank");
    m.ldh_a_imm(0x44);
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_C, "armadilha_espera_vblank");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x40); // LCD desligada para escrever VRAM
    // Mapa e atributos: sem limpar o mapa de atributos (banco 1), o
    // tile podia vir do banco 1 com outra paleta e a armadilha saia
    // branca no emulador real em vez de vermelha.
    for banco in [0u8, 1] {
        m.ld_r_imm(REG_A, banco);
        m.ldh_imm_a(0x4f);
        m.ld_hl_imm(0x9800);
        m.ld_bc_imm(0x0400);
        let rotulo = format!("armadilha_limpa_mapa{banco}");
        m.rotulo(&rotulo);
        m.xor_r(REG_A);
        m.ld_hl_mais_a();
        m.dec_bc();
        m.ld_r_r(REG_A, REG_B);
        m.or_r(REG_C);
        m.jp_cond_rotulo(COND_NZ, &rotulo);
    }
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ld_hl_imm(0x8000);
    m.ld_r_imm(REG_B, 16);
    m.rotulo("armadilha_tile_cheio");
    m.ld_r_imm(REG_A, 0xff);
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "armadilha_tile_cheio");
    // Tile cheio usa a cor 3, nao a 0: as quatro cores da paleta 0
    // viram vermelho, para nao depender do indice.
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x68);
    m.ld_r_imm(REG_B, 4);
    m.rotulo("armadilha_paleta");
    m.ld_r_imm(REG_A, 0x1f);
    m.ldh_imm_a(0x69);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x69); // vermelho RGB555 do GBC (R nos bits baixos)
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "armadilha_paleta");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x42);
    m.ldh_imm_a(0x43);
    m.ld_r_imm(REG_A, 0x81); // LCD + BG, sem sprites nem janela
    m.ldh_imm_a(0x40);
    m.rotulo("despachar_travado");
    m.halt();
    m.jp_rotulo("despachar_travado");
}

fn montar_pilha_e_flags(m: &mut Montador) {
    // Empilha A na pilha emulada ($0100+S do NES = $C100+S). Preserva
    // BC, DE, HL e o proprio A.
    m.rotulo("empilhar_a");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ESTADO_S);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0xc1);
    m.ld_r_r(REG_A, REG_B);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(ESTADO_S);
    m.dec_r(REG_A);
    m.ld_mem_a(ESTADO_S);
    m.ld_r_r(REG_A, REG_B);
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ret();

    // Desempilha para A. Preserva BC, DE, HL.
    m.rotulo("desempilhar_a");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.ld_a_mem(ESTADO_S);
    m.inc_r(REG_A);
    m.ld_mem_a(ESTADO_S);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0xc1);
    m.ld_r_r(REG_A, REG_HL);
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ret();

    // Atualiza P a partir de: B = resultado, C = flags SM83 apos a
    // operacao (Z no bit7, carry no bit4), D = bits N/V forcados,
    // E = mascara das flags do 6502 a atualizar. Preserva BC, DE, HL.
    m.rotulo("atualizar_p");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.xor_r(REG_A);
    m.ld_mem_a(TEMP0);
    m.bit_r(7, REG_B);
    m.jp_cond_rotulo(COND_Z, "atualizar_p_sem_n");
    m.ld_a_mem(TEMP0);
    m.or_imm(0x80);
    m.ld_mem_a(TEMP0);
    m.rotulo("atualizar_p_sem_n");
    m.bit_r(7, REG_C);
    m.jp_cond_rotulo(COND_Z, "atualizar_p_sem_z");
    m.ld_a_mem(TEMP0);
    m.or_imm(0x02);
    m.ld_mem_a(TEMP0);
    m.rotulo("atualizar_p_sem_z");
    m.bit_r(4, REG_C);
    m.jp_cond_rotulo(COND_Z, "atualizar_p_sem_c");
    m.ld_a_mem(TEMP0);
    m.or_imm(0x01);
    m.ld_mem_a(TEMP0);
    m.rotulo("atualizar_p_sem_c");
    m.ld_r_r(REG_A, REG_D);
    m.and_imm(0xc0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP0);
    m.or_r(REG_B);
    m.ld_mem_a(TEMP0);
    // P = (P & ~E) | (TEMP0 & E), com U=1 e B=0 sempre no estado.
    m.ld_r_r(REG_A, REG_E);
    m.cpl();
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ESTADO_P);
    m.and_r(REG_B);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP0);
    m.and_r(REG_E);
    m.or_r(REG_B);
    m.and_imm(0xef);
    m.or_imm(0x20);
    m.ld_mem_a(ESTADO_P);
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ret();
}

fn montar_memoria(m: &mut Montador, config: ConfigRuntime) {
    // ler_rom_direto: A = banco da PRG, HL = janela $4000-$7FFF ->
    // A = valor. Preserva BC/DE/HL (estado residente; usa TEMP0).
    // Mora no banco 0 porque quem chama esta na
    // janela comutavel: trocar o banco inline trocaria o codigo sob
    // o PC. DI/EI protege o retorno de quem chamou.
    m.rotulo("ler_rom_direto");
    m.di();
    m.ld_mem_a(0x2000);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_mem_a(TEMP0);
    m.ld_a_mem(BANCO_CODIGO);
    m.ld_mem_a(0x2000);
    m.ei();
    m.ld_a_mem(TEMP0);
    m.ret();

    // ler_memoria: HL = endereco NES -> A = valor. Preserva BC, DE, HL.
    m.rotulo("ler_memoria");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.call_rotulo("ler_interno");
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ret();

    // escrever_memoria: HL = endereco NES, A = valor. Preserva tudo.
    m.rotulo("escrever_memoria");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.push_af();
    m.call_rotulo("escrever_interno");
    m.pop_af();
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ret();

    // ler_interno: HL -> A, destroi BC, DE, HL.
    m.rotulo("ler_interno");
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "ler_ram");
    m.cp_imm(0x40);
    m.jp_cond_rotulo(COND_C, "ler_ppu");
    m.cp_imm(0x60);
    m.jp_cond_rotulo(COND_C, "ler_io");
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_C, "ler_sram");
    // PRG ROM: janela $4000-$7FFF do MBC5. UxROM: $8000-$BFFF le do
    // banco comutavel corrente (base + MAPPER_BANCO_PRG), $C000 do
    // ultimo fixo. NROM/CNROM: bancos fixos prg0/prg1.
    if config.mapper == 2 {
        m.ld_r_r(REG_A, REG_H);
        m.cp_imm(0xc0);
        m.jp_cond_rotulo(COND_NC, "ler_rom_fixo");
        m.ld_a_mem(MAPPER_BANCO_PRG);
        m.add_a_imm(config.banco_prg0);
        m.ld_r_r(REG_B, REG_A);
        m.jp_rotulo("ler_rom_banco");
        m.rotulo("ler_rom_fixo");
        m.ld_r_imm(REG_B, config.banco_prg1);
    } else {
        m.ld_r_imm(REG_B, config.banco_prg0);
        m.ld_r_r(REG_A, REG_H);
        m.cp_imm(0xc0);
        m.jp_cond_rotulo(COND_C, "ler_rom_banco");
        m.ld_r_imm(REG_B, config.banco_prg1);
    }
    m.rotulo("ler_rom_banco");
    // DI/EI: o PC esta no banco 0, mas quem chamou pode estar em
    // $4000-$7FFF; interromper com o banco da PRG mapeado faria o
    // retorno executar dados da PRG como codigo.
    m.di();
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(0x2000);
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x3f);
    m.or_imm(0x40);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(BANCO_CODIGO);
    m.ld_mem_a(0x2000);
    m.ei();
    m.ld_r_r(REG_A, REG_B);
    m.ret();
    m.rotulo("ler_ram");
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x07);
    m.or_imm(0xc0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_HL);
    m.ret();
    m.rotulo("ler_sram");
    m.ld_r_r(REG_A, REG_H);
    m.add_a_imm(0x40); // $6000-$7FFF -> $A000-$BFFF
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_HL);
    m.ret();
    m.rotulo("ler_io");
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x40);
    m.jp_cond_rotulo(COND_NZ, "ler_zero");
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0x16);
    m.jp_cond_rotulo(COND_Z, "ler_joypad");
    m.cp_imm(0x15);
    m.jp_cond_rotulo(COND_Z, "ler_apu_estado");
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_NC, "ler_zero");
    // Registradores APU sombreados.
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_r(REG_A, REG_HL);
    m.ret();
    m.rotulo("ler_apu_estado");
    m.ld_a_mem(APU_ESTADO);
    m.and_imm(0x1f);
    m.ret();
    m.rotulo("ler_zero");
    m.xor_r(REG_A);
    m.ret();

    // escrever_interno: HL = endereco, A = valor. Destroi BC, DE, HL.
    // O valor e guardado em TEMP1 porque varias rotas usam A.
    m.rotulo("escrever_interno");
    m.ld_mem_a(TEMP1);
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "escrever_ram");
    m.cp_imm(0x40);
    m.jp_cond_rotulo(COND_C, "escrever_ppu");
    m.cp_imm(0x60);
    m.jp_cond_rotulo(COND_C, "escrever_io");
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_C, "escrever_sram");
    if config.mapper == 2 || config.mapper == 3 {
        m.jp_rotulo("escrever_mapper");
    } else {
        m.ret(); // escrita em ROM: mapper 0 nao tem registrador
    }
    // escrever_mapper (etapa 8): HL = endereco $8000-$FFFF,
    // TEMP1 = valor escrito. Conflito de barramento UxROM/CNROM:
    // efetivo = valor & byte da ROM no endereco (TEMP0; TEMP1 fica
    // com o valor original para o RMW conferir as flags).
    // Destroi BC/DE/HL; quem chama preserva o estado residente.
    m.rotulo("escrever_mapper");
    if config.mapper == 2 || config.mapper == 3 {
        m.push_hl();
        m.call_rotulo("ler_interno");
        m.pop_hl();
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(TEMP1);
        m.and_r(REG_B);
        m.ld_mem_a(TEMP0);
        if config.mapper == 2 {
            m.and_imm(config.bancos_prg - 1);
            m.ld_mem_a(MAPPER_BANCO_PRG);
            m.ret();
        } else {
            m.and_imm(config.bancos_chr_8k - 1);
            m.ld_r_r(REG_B, REG_A);
            m.ld_a_mem(MAPPER_BANCO_CHR);
            m.cp_r(REG_B);
            m.ret_cond(COND_Z); // mesmo banco: nada a reconverter
            m.ld_r_r(REG_A, REG_B);
            m.ld_mem_a(MAPPER_BANCO_CHR);
            // Reconversao do banco CHR de 8 KiB inteiro para a VRAM.
            // Com a LCD ligada espera o VBlank e desliga: escrever
            // VRAM no modo 3 e ignorado no hardware. Troca no meio
            // da varredura (split CHR) nao e suportada — declarado.
            m.ldh_a_imm(0x40);
            m.ld_mem_a(MAPPER_LCDC_SALVO);
            m.bit_r(7, REG_A);
            m.jp_cond_rotulo(COND_Z, "mapper_chr_converte");
            m.rotulo("mapper_chr_espera_vblank");
            m.ldh_a_imm(0x44);
            m.cp_imm(144);
            m.jp_cond_rotulo(COND_C, "mapper_chr_espera_vblank");
            m.xor_r(REG_A);
            m.ldh_imm_a(0x40);
            m.call_rotulo("converter_chr");
            m.ld_a_mem(MAPPER_LCDC_SALVO);
            m.ldh_imm_a(0x40);
            m.ret();
            m.rotulo("mapper_chr_converte");
            m.call_rotulo("converter_chr");
            m.ret();
        }
    } else {
        m.ret();
    }
    m.rotulo("escrever_ram");
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x07);
    m.or_imm(0xc0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.ret();
    m.rotulo("escrever_sram");
    m.ld_r_r(REG_A, REG_H);
    m.add_a_imm(0x40);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.ret();
    m.rotulo("escrever_io");
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x40);
    m.ret_cond(COND_NZ);
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0x14);
    m.jp_cond_rotulo(COND_Z, "escrever_dma_oam");
    m.cp_imm(0x16);
    m.jp_cond_rotulo(COND_Z, "escrever_joypad");
    m.cp_imm(0x15);
    m.jp_cond_rotulo(COND_Z, "escrever_apu_estado");
    m.cp_imm(0x20);
    m.ret_cond(COND_NC);
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.call_rotulo("aplicar_apu");
    m.ret();
    m.rotulo("escrever_apu_estado");
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(APU_ESTADO);
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_imm(REG_L, 0x15);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.call_rotulo("aplicar_apu"); // L=$15: gate off dos desabilitados
    m.ret();
    m.rotulo("escrever_dma_oam");
    // OAM incremental exata: com a assinatura do buffer igual a
    // atual, compara a fonte direta (RAM/SRAM) com a sombra byte
    // a byte. Identica: pula copia, conversao e o sujo do video
    // (a condicao do sprite 0 nao e zerada: ela so depende da
    // mascara e do Y do sprite 0, e escrita de mascara/$2004
    // zera o cache; com a OAM identica ele continua exato).
    // Diferente na primeira divergencia: copia completa pelo
    // caminho de sempre. Sem hash: nenhuma colisao possivel.
    // Assinatura diferente ou pagina generica (ROM/PPU/APU):
    // copia direta, sem comparar (a conversao vai rodar de
    // qualquer jeito e comparar custaria mais que copiar).
    m.call_rotulo("oam_assinatura_atual");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(OAM_ASSINATURA);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "dma_copia");
    m.ld_a_mem(TEMP1);
    m.cp_imm(0x20);
    m.jr_cond_rotulo(COND_C, "dma_compara_ram");
    m.cp_imm(0x60);
    m.jp_cond_rotulo(COND_C, "dma_copia");
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_NC, "dma_copia");
    m.add_a_imm(0x40); // SRAM $6000-$7FFF -> $A000-$BFFF
    m.jr_rotulo("dma_compara");
    m.rotulo("dma_compara_ram");
    m.and_imm(0x07);
    m.or_imm(0xc0);
    m.rotulo("dma_compara");
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_L, 0);
    m.ld_de_imm(OAM_NES);
    // Comparacao exata byte a byte com saida na primeira
    // divergencia (etapa 11): no caminho identico custa os
    // mesmos 32 T/byte do XOR acumulado anterior, mas nao
    // compara ate 31 bytes a mais quando a OAM mudou no inicio
    // do bloco. Sem hash: nenhuma colisao possivel.
    m.ld_r_imm(REG_B, 16); // 16 blocos de 16 bytes = 256 (alcance do JR)
    m.rotulo("dma_compara_laco");
    for _ in 0..16 {
        m.ld_a_de();
        m.inc_r(REG_E);
        m.cp_r(REG_HL);
        m.jr_cond_rotulo(COND_NZ, "dma_diferente");
        m.inc_r(REG_L);
    }
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "dma_compara_laco");
    m.ret(); // identica e assinatura igual: nada a fazer
    m.rotulo("dma_diferente");
    m.rotulo("dma_copia");
    // Copia a pagina TEMP1<<8 para a sombra OAM, byte a byte pelo mapa
    // do NES (funciona para RAM e ROM). O jogo perde ~513 ciclos no
    // hardware; aqui a copia e imediata (sem precisao de ciclos).
    // Caminho rapido: pagina na RAM espelhada ou na SRAM copia direto,
    // sem ler_interno byte a byte (era ~5% do tempo na partida).
    m.ld_a_mem(TEMP1);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "dma_ram");
    m.cp_imm(0x60);
    m.jp_cond_rotulo(COND_C, "dma_generico");
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_NC, "dma_generico");
    m.add_a_imm(0x40); // SRAM $6000-$7FFF -> $A000-$BFFF
    m.jp_rotulo("dma_direto");
    m.rotulo("dma_ram");
    m.and_imm(0x07);
    m.or_imm(0xc0);
    m.rotulo("dma_direto");
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_L, 0);
    m.ld_de_imm(OAM_NES);
    m.ld_r_imm(REG_B, 16); // 16 voltas de 16 bytes = 256
    m.rotulo("dma_direto_laco");
    for _ in 0..16 {
        m.ld_a_hl_mais();
        m.ld_de_a();
        // Destino OAM_NES e alinhado em pagina e sao 256 bytes:
        // inc e basta (o wrap final nao e usado).
        m.inc_r(REG_E);
    }
    m.dec_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "dma_direto_laco");
    m.jp_rotulo("dma_fim");
    m.rotulo("dma_generico");
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_L, 0);
    m.ld_de_imm(OAM_NES);
    m.ld_r_imm(REG_B, 0); // 256 bytes
    m.rotulo("dma_laco");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.call_rotulo("ler_interno");
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ld_de_a();
    m.inc_de();
    m.inc_hl();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "dma_laco");
    m.rotulo("dma_fim");
    m.xor_r(REG_A);
    m.ldh_imm_a((SPRITE0_CONDICAO & 0xff) as u8);
    // O buffer convertido nao reflete (ainda) a sombra nova.
    m.ld_r_imm(REG_A, 0xff);
    m.ld_mem_a(OAM_ASSINATURA);
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x11);
    m.ld_mem_a(VIDEO_SUJO);
    m.ret();
}

fn montar_ppu(m: &mut Montador, config: ConfigRuntime) {
    // ---- leitura $2000-$3FFF (HL = endereco, registrador = L & 7) ----
    m.rotulo("ler_ppu");
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0x07);
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_Z, "ler_ppu_estado");
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_Z, "ler_ppu_oam");
    m.cp_imm(7);
    m.jp_cond_rotulo(COND_Z, "ler_ppu_dados");
    m.xor_r(REG_A);
    m.ret();
    m.rotulo("ler_ppu_estado");
    // Etapa 7: preserva BC/DE (estado residente) usando A/HL e
    // TEMP2/TEMP3 da HRAM; o shim vira salto de cauda, sem
    // push/call/pop por leitura. O laco de espera do split le
    // $2002 dezenas de vezes por quadro.
    // Caminho rapido: sprite 0 ja travado (bit6) ou renderizacao
    // desligada nao mudam com a leitura; so limpa alternancia e o
    // bit7 da sombra.
    m.ldh_a_imm((PPU_ESTADO & 0xff) as u8);
    m.ldh_imm_a((TEMP2 & 0xff) as u8); // estado a devolver
    m.bit_r(6, REG_A);
    m.jp_cond_rotulo(COND_NZ, "ler_ppu_estado_fim");
    // Condicao do hit em cache (etapa 7): mascara e Y do sprite 0
    // so mudam por escrever_ppu_mascara/DMA/$2004, que invalidam.
    m.ldh_a_imm((SPRITE0_CONDICAO & 0xff) as u8);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "sprite0_condicao_calcula");
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_Z, "ler_ppu_estado_fim");
    m.jr_rotulo("sprite0_leituras");
    m.rotulo("sprite0_condicao_calcula");
    m.ld_a_mem(PPU_MASCARA);
    m.and_imm(0x18);
    m.cp_imm(0x18);
    m.jr_cond_rotulo(COND_NZ, "sprite0_condicao_impossivel");
    m.ld_a_mem(OAM_NES);
    m.cp_imm(239);
    m.jr_cond_rotulo(COND_NC, "sprite0_condicao_impossivel");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a((SPRITE0_CONDICAO & 0xff) as u8);
    m.jr_rotulo("sprite0_leituras");
    m.rotulo("sprite0_condicao_impossivel");
    m.ld_r_imm(REG_A, 2);
    m.ldh_imm_a((SPRITE0_CONDICAO & 0xff) as u8);
    m.jp_rotulo("ler_ppu_estado_fim");
    m.rotulo("sprite0_leituras");
    // Sprite 0 hit aproximado: BG e sprites ligados (os dois, como
    // no hardware), sprite 0 dentro da tela e LY passou do topo
    // dele. Y >= 239 e sprite escondido (o padrao $FF nao pode
    // transbordar para 0 e gerar hit falso).
    // Linha virtual: cada leitura de $2002 avanca o relogio do
    // sprite 0. Sem isso, o laco de espera do split ficava preso ao
    // LY real e cada quadro de logica custava varios quadros do GBC.
    m.ldh_a_imm((SPRITE0_LEITURAS & 0xff) as u8);
    m.cp_imm(255);
    m.jr_cond_rotulo(COND_Z, "sprite0_leituras_cheio");
    m.inc_r(REG_A);
    m.ldh_imm_a((SPRITE0_LEITURAS & 0xff) as u8);
    m.rotulo("sprite0_leituras_cheio");
    // Limiar em cache: a divisao por 5 a cada leitura custava
    // centenas de ciclos por volta do laco.
    m.ld_a_mem(OAM_NES);
    m.ld_r_r(REG_L, REG_A);
    m.ldh_a_imm((SPRITE0_Y_CACHE & 0xff) as u8);
    m.cp_r(REG_L);
    m.jr_cond_rotulo(COND_Z, "sprite0_limiar_cache");
    m.ld_r_r(REG_A, REG_L);
    m.ldh_imm_a((SPRITE0_Y_CACHE & 0xff) as u8);
    // Limiar em linhas do GBC: (Y+1) * 144/240 = (Y+1)*3/5.
    // HL = (Y+1)*3 (9 bits); divide por 5 subtraindo, quociente
    // em TEMP3 (maximo 144). So no cache miss.
    m.inc_r(REG_A);
    m.ld_r_r(REG_L, REG_A);
    m.add_a_r(REG_L);
    m.add_a_r(REG_L);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0);
    m.jr_cond_rotulo(COND_NC, "sprite0_sem_carry");
    m.ld_r_imm(REG_H, 1);
    m.rotulo("sprite0_sem_carry");
    m.xor_r(REG_A);
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    m.rotulo("sprite0_divide");
    m.ld_r_r(REG_A, REG_L);
    m.sub_imm(5);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.sbc_a_imm(0);
    m.ld_r_r(REG_H, REG_A);
    m.jr_cond_rotulo(COND_C, "sprite0_limiar_pronto");
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.inc_r(REG_A);
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    m.jp_rotulo("sprite0_divide");
    m.rotulo("sprite0_limiar_pronto");
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.ldh_imm_a((SPRITE0_LIMIAR & 0xff) as u8);
    m.rotulo("sprite0_limiar_cache");
    m.ldh_a_imm((SPRITE0_LIMIAR & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A); // L = limiar
    // Hit se o LY real ja passou do limiar ou se as leituras
    // virtuais ja passaram da metade do limiar (o manipulador
    // comecou atrasado e nao deve esperar o proximo quadro).
    m.ldh_a_imm(0x44); // LY
    m.cp_r(REG_L);
    m.jr_cond_rotulo(COND_C, "sprite0_testar_virtual");
    m.cp_imm(144);
    m.jr_cond_rotulo(COND_C, "sprite0_hit");
    m.rotulo("sprite0_testar_virtual");
    m.ld_r_r(REG_A, REG_L);
    m.srl_r(REG_A);
    m.add_a_imm(8);
    m.ld_r_r(REG_L, REG_A);
    m.ldh_a_imm((SPRITE0_LEITURAS & 0xff) as u8);
    m.cp_r(REG_L);
    m.jp_cond_rotulo(COND_C, "ler_ppu_estado_fim");
    m.rotulo("sprite0_hit");
    // Latch: fica setado ate o inicio do proximo quadro.
    m.ldh_a_imm((PPU_ESTADO & 0xff) as u8);
    m.or_imm(0x40);
    m.ldh_imm_a((PPU_ESTADO & 0xff) as u8);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.or_imm(0x40);
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.rotulo("ler_ppu_estado_fim");
    m.xor_r(REG_A);
    m.ldh_imm_a((PPU_ALTERNANCIA & 0xff) as u8);
    m.ldh_a_imm((TEMP2 & 0xff) as u8); // estado a devolver
    m.bit_r(7, REG_A);
    m.ret_cond(COND_Z); // bit7 ja limpo na sombra
    m.and_imm(0x7f);
    m.ldh_imm_a((PPU_ESTADO & 0xff) as u8);
    m.or_imm(0x80);
    m.ret();
    m.rotulo("ler_ppu_oam");
    m.ld_a_mem(OAM_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (OAM_NES >> 8) as u8);
    m.ld_r_r(REG_A, REG_HL);
    m.ret();

    // Leitura de $2007 com buffer (paleta le direto).
    m.rotulo("ler_ppu_dados");
    m.call_rotulo("carregar_endereco_ppu"); // HL = endereco VRAM
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x3f);
    m.jp_cond_rotulo(COND_NC, "ler_ppu_paleta");
    m.ld_a_mem(PPU_LEITURA);
    m.ld_r_r(REG_B, REG_A);
    m.push_bc();
    m.call_rotulo("ler_byte_vram");
    m.ld_mem_a(PPU_LEITURA);
    m.call_rotulo("incrementar_endereco_ppu");
    m.pop_bc();
    m.ld_r_r(REG_A, REG_B);
    m.ret();
    m.rotulo("ler_ppu_paleta");
    m.call_rotulo("indice_paleta"); // A = indice 0-31 (usa L)
    // PALETA = $C820: o byte baixo entra na soma, senao o indice
    // cai em $C800+indice, em cima do estado da CPU (ESTADO_S!).
    m.add_a_imm((PALETA & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (PALETA >> 8) as u8);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_B, REG_A);
    m.push_bc();
    m.call_rotulo("incrementar_endereco_ppu");
    m.pop_bc();
    m.ld_r_r(REG_A, REG_B);
    m.ret();

    m.rotulo("carregar_endereco_ppu");
    m.ld_a_mem(PPU_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ret();

    m.rotulo("incrementar_endereco_ppu");
    m.ld_a_mem(PPU_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(2, REG_A);
    m.jp_cond_rotulo(COND_NZ, "incrementar_32");
    m.inc_hl();
    m.jp_rotulo("incrementar_fim");
    m.rotulo("incrementar_32");
    m.ld_bc_imm(32);
    m.add_hl_bc();
    m.rotulo("incrementar_fim");
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x3f);
    m.ld_mem_a(PPU_ENDERECO + 1);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(PPU_ENDERECO);
    m.ret();

    // Indice de paleta a partir de L, com espelhos $3F10/14/18/1C.
    m.rotulo("indice_paleta");
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0x1f);
    m.ld_r_r(REG_B, REG_A);
    m.and_imm(0x13);
    m.cp_imm(0x10);
    m.ld_r_r(REG_A, REG_B);
    m.ret_cond(COND_NZ);
    m.sub_imm(0x10);
    m.ret();

    // Enfase de cor do $2001 (etapa 13): no NTSC, cada bit de enfase
    // atenua os canais NAO enfatizados (bit5=vermelho, bit6=verde,
    // bit7=azul; no PAL vermelho/verde trocam, declarado em
    // docs/apresentacao-grafica.md). Aproximacao: canal sem enfase
    // vira 3/4 do valor; os tres bits juntos escurecem tudo, como no
    // hardware. paleta_atenuar: E -> E - E/4, destroi A e H.
    m.rotulo("paleta_atenuar");
    m.ld_r_r(REG_A, REG_E);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_E);
    m.sub_r(REG_H);
    m.ld_r_r(REG_E, REG_A);
    m.ret();
    // paleta_aplicar_enfase: BC = RGB555 (B baixo, C alto) -> BC com
    // a enfase vigente. Destroi A, DE, HL. Sem enfase, retorna ja.
    m.rotulo("paleta_aplicar_enfase");
    m.ld_a_mem(PALETA_ENFASE);
    m.and_imm(0xe0);
    m.ret_cond(COND_Z);
    m.ld_r_r(REG_D, REG_A); // D = bits de enfase
    m.ld_r_r(REG_A, REG_B);
    m.and_imm(31); // R
    m.ld_r_r(REG_E, REG_A);
    m.bit_r(5, REG_D);
    m.jr_cond_rotulo(COND_NZ, "enfase_r_pronto");
    m.call_rotulo("paleta_atenuar");
    m.rotulo("enfase_r_pronto");
    m.push_de(); // D = enfase, E = R
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(3);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_r(REG_A, REG_B);
    for _ in 0..5 { m.srl_r(REG_A); }
    m.or_r(REG_E); // G = ((C&3)<<3) | (B>>5)
    m.ld_r_r(REG_E, REG_A);
    m.pop_hl(); // H = enfase, L = R
    m.ld_r_r(REG_D, REG_H);
    m.bit_r(6, REG_D);
    m.jr_cond_rotulo(COND_NZ, "enfase_g_pronto");
    m.call_rotulo("paleta_atenuar");
    m.rotulo("enfase_g_pronto");
    m.push_de(); // D = enfase, E = G
    m.push_hl(); // H = enfase, L = R
    m.ld_r_r(REG_A, REG_C);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.and_imm(31); // B (azul)
    m.ld_r_r(REG_E, REG_A);
    m.bit_r(7, REG_D);
    m.jr_cond_rotulo(COND_NZ, "enfase_b_pronto");
    m.call_rotulo("paleta_atenuar");
    m.rotulo("enfase_b_pronto");
    m.pop_hl(); // L = R
    m.pop_bc(); // C = G (B = enfase, descartado)
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(7);
    for _ in 0..5 { m.add_a_r(REG_A); }
    m.or_r(REG_L);
    m.ld_r_r(REG_L, REG_A); // L = byte baixo: R | (G&7)<<5
    m.ld_r_r(REG_A, REG_E);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_E, REG_A); // E = azul<<2
    m.ld_r_r(REG_A, REG_C);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.or_r(REG_E);
    m.ld_r_r(REG_C, REG_A); // C = byte alto: (G>>3) | azul<<2
    m.ld_r_r(REG_B, REG_L);
    m.ret();
    // paleta_recalcular_sombras: refaz as 32 sombras RGB555 a partir
    // dos indices guardados em PALETA, com cinza (indice & $30) e
    // enfase vigentes, e suja todos os slots para a ISR reescrever
    // BCPS/OCPS no proximo VBlank. Preserva BC, DE, HL (residentes).
    // So roda quando os bits de cinza/enfase mudam.
    m.rotulo("paleta_recalcular_sombras");
    m.push_bc();
    m.push_de();
    m.push_hl();
    m.ld_r_imm(REG_B, 0); // B = slot
    m.rotulo("paleta_recalcular_laco");
    m.push_bc();
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm((PALETA & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (PALETA >> 8) as u8);
    m.ld_r_r(REG_A, REG_HL);
    m.and_imm(0x3f);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(PALETA_ENFASE);
    m.bit_r(0, REG_A);
    m.jr_cond_rotulo(COND_Z, "paleta_recalcular_sem_cinza");
    m.ld_r_r(REG_A, REG_E);
    m.and_imm(0x30); // cinza: so a linha de brilho sobrevive
    m.ld_r_r(REG_E, REG_A);
    m.rotulo("paleta_recalcular_sem_cinza");
    m.ld_r_r(REG_A, REG_E);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0);
    m.add_hl_hl();
    m.ld_de_rotulo("paleta_rgb555");
    m.add_hl_de();
    m.ld_r_r(REG_B, REG_HL);
    m.inc_hl();
    m.ld_r_r(REG_C, REG_HL);
    m.call_rotulo("paleta_aplicar_enfase");
    m.ld_r_r(REG_D, REG_B);
    m.ld_r_r(REG_E, REG_C);
    m.pop_bc(); // B = slot
    m.push_bc();
    m.ld_r_r(REG_A, REG_B);
    m.add_a_r(REG_A);
    m.add_a_imm((PALETA_RGB_SOMBRA & 0xff) as u8); // $C0+62 nao cruza pagina
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (PALETA_RGB_SOMBRA >> 8) as u8);
    m.ld_r_r(REG_HL, REG_D);
    m.inc_hl();
    m.ld_r_r(REG_HL, REG_E);
    m.pop_bc();
    m.inc_r(REG_B);
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(32);
    m.jr_cond_rotulo(COND_NZ, "paleta_recalcular_laco");
    m.ld_r_imm(REG_A, 0xff);
    for i in 0..4u16 {
        m.ld_mem_a(PALETA_SUJA_MASK + i);
    }
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x08);
    m.ld_mem_a(VIDEO_SUJO);
    m.ld_r_imm(REG_A, 0x7f);
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x08);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.pop_hl();
    m.pop_de();
    m.pop_bc();
    m.ret();

    // ler_byte_vram: HL = endereco VRAM do NES -> A. Destroi BC, DE, HL.
    m.rotulo("ler_byte_vram");
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "ler_byte_chr");
    m.cp_imm(0x3f);
    m.jp_cond_rotulo(COND_NC, "ler_byte_paleta");
    m.call_rotulo("endereco_sombra_nametable"); // DE = sombra, banco trocado
    m.ld_a_de();
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ld_r_r(REG_A, REG_B);
    m.ret();
    m.rotulo("ler_byte_paleta");
    m.call_rotulo("indice_paleta");
    // PALETA = $C820: o byte baixo entra na soma, senao o indice
    // cai em $C800+indice, em cima do estado da CPU (ESTADO_S!).
    m.add_a_imm((PALETA & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (PALETA >> 8) as u8);
    m.ld_r_r(REG_A, REG_HL);
    m.ret();
    m.rotulo("ler_byte_chr");
    // Aproximacao: devolve o byte intercalado do GBC correspondente.
    m.call_rotulo("destino_chr_vram"); // DE = destino, VBK ajustado
    m.ld_a_de();
    m.ld_r_r(REG_B, REG_A);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ld_r_r(REG_A, REG_B);
    m.ret();

    // endereco_sombra_nametable: HL = $2000-$3EFF -> DE na sombra
    // (banco WRAM de video ja selecionado na saida).
    m.rotulo("endereco_sombra_nametable");
    m.ld_r_r(REG_A, REG_H);
    match config.espelhamento {
        Espelhamento::Horizontal => {
            // Fisica = bit11 do endereco.
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::Vertical => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::QuatroTelas => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x03);
        }
    }
    // D = $D0 + fisica*4 + (H & 3); E = L.
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x03);
    m.add_a_r(REG_D);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_E, REG_L);
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ret();

    // destino_chr_vram: HL = $0000-$1FFF -> DE na VRAM do GBC com VBK
    // ajustado para a metade (pattern table) correspondente.
    m.rotulo("destino_chr_vram");
    m.ld_r_r(REG_A, REG_H);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.and_imm(0x01);
    m.ldh_imm_a(0x4f);
    // E = (L & $F0) + ((L & 7) << 1) + ((L >> 3) & 1)
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0xf0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0x07);
    m.add_a_r(REG_A);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.and_imm(0x01);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_E, REG_A);
    // D = $80 | (H & $0F)
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x0f);
    m.or_imm(0x80);
    m.ld_r_r(REG_D, REG_A);
    m.ret();

    // ---- escrita $2000-$3FFF (HL = endereco, TEMP1 = valor) ----
    m.rotulo("escrever_ppu");
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0x07);
    m.cp_imm(0);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_ctrl");
    m.cp_imm(1);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_mascara");
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_oam_endereco");
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_oam_dados");
    m.cp_imm(5);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_rolagem");
    m.cp_imm(6);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_endereco");
    m.cp_imm(7);
    m.jp_cond_rotulo(COND_Z, "escrever_ppu_dados");
    m.ret();
    m.rotulo("escrever_ppu_ctrl");
    m.ld_a_mem(PPU_CTRL);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(PPU_CTRL);
    m.xor_r(REG_B);
    m.ld_r_r(REG_C, REG_A);
    // Bit3 (pattern de sprite) e bit5 (8x16) mudam a conversao
    // da OAM; o bit5 nao sujava nada e o tamanho de sprite ficava
    // velho ate outra escrita sujar a OAM (etapa 5).
    m.and_imm(0x28);
    m.jp_cond_rotulo(COND_Z, "ctrl_mesmo_sprite");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x10);
    m.ld_mem_a(VIDEO_SUJO);
    m.rotulo("ctrl_mesmo_sprite");
    m.ld_r_r(REG_A, REG_C);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_Z, "ctrl_mesma_pattern");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x04);
    m.ld_mem_a(VIDEO_SUJO);
    m.rotulo("ctrl_mesma_pattern");
    // NT base ou pattern do BG mudaram: a decisao da faixa pode mudar.
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x13);
    m.jp_cond_rotulo(COND_Z, "ctrl_faixa_mesma");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.ld_r_imm(REG_A, 0x7f); // NT/pattern novos: compara tudo
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.rotulo("ctrl_faixa_mesma");
    m.ld_a_mem(TEMP1);
    // Ligar o NMI (bit7 0->1) durante o VBlank dispara na hora, como
    // no hardware; nao espera o proximo quadro.
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_Z, "ctrl_sem_nmi_novo");
    m.ld_r_r(REG_A, REG_B);
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_NZ, "ctrl_sem_nmi_novo");
    m.ld_a_mem(PPU_ESTADO);
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_Z, "ctrl_sem_nmi_novo");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0x3f);
    m.cp_imm(config.teto_fila_nmi);
    m.jp_cond_rotulo(COND_NC, "ctrl_sem_nmi_novo");
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.inc_r(REG_A);
    m.ldh_imm_a((NMI_PENDENTE & 0xff) as u8);
    m.rotulo("ctrl_sem_nmi_novo");
    // Loopy: ctrl bits0-1 sao os bits10-11 de t.
    m.ld_a_mem(PPU_T + 1);
    m.and_imm(0xf3);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.and_imm(0x03);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.or_r(REG_B);
    m.ld_mem_a(PPU_T + 1);
    m.call_rotulo("sincronizar_rolagem_loopy");
    m.call_rotulo("aplicar_rolagem_imediata");
    m.jp_rotulo("video_sujo_e_volta");
    m.rotulo("escrever_ppu_mascara");
    m.xor_r(REG_A);
    m.ldh_imm_a((SPRITE0_CONDICAO & 0xff) as u8);
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(PPU_MASCARA);
    // Cinza (bit 0) e enfase de cor (bits 5-7) do $2001 (etapa 13):
    // ate a etapa 12 eram ignorados. Mudou, recalcula as 32 sombras
    // RGB555 e suja todos os slots; nao mudou, custo de uma
    // comparacao. Fica antes do retorno antecipado de renderizacao
    // desligada: jogo pode mudar a enfase com a tela apagada.
    m.ld_a_mem(TEMP1);
    m.and_imm(0xe1);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PALETA_ENFASE);
    m.cp_r(REG_B);
    m.jr_cond_rotulo(COND_Z, "mascara_enfase_igual");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(PALETA_ENFASE);
    m.call_rotulo("paleta_recalcular_sombras");
    m.rotulo("mascara_enfase_igual");
    m.ld_a_mem(TEMP1); // o fluxo abaixo espera A = mascara escrita
    // Split desliga a renderizacao no meio do quadro e religa no
    // proximo: sujar o video a cada alternancia forcava copia da
    // janela inteira e amostragem da fase desligada (paleta de
    // fundo no backdrop, letras sumindo). So suja quando a mascara
    // de apresentacao muda de verdade: BG/sprites ligando com
    // valores diferentes dos travados, ou religando apos a tela ter
    // sido apagada por desligamento sustentado.
    m.and_imm(0x18);
    m.ret_cond(COND_Z); // desligando: a apresentacao mantem a travada
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(MASCARA_LIGOU);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(MASCARA_LIGADA);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(MASCARA_LIGADA);
    m.xor_r(REG_C);
    m.and_imm(0x18);
    m.jp_cond_rotulo(COND_NZ, "mascara_suja");
    m.ld_a_mem(TELA_APAGADA);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.xor_r(REG_A);
    m.ld_mem_a(TELA_APAGADA);
    m.rotulo("mascara_suja");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x19);
    m.ld_mem_a(VIDEO_SUJO);
    m.ret();
    m.rotulo("escrever_ppu_oam_endereco");
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(OAM_ENDERECO);
    m.ret();
    m.rotulo("escrever_ppu_oam_dados");
    m.xor_r(REG_A);
    m.ldh_imm_a((SPRITE0_CONDICAO & 0xff) as u8);
    m.ld_a_mem(OAM_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (OAM_NES >> 8) as u8);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(OAM_ENDERECO);
    m.inc_r(REG_A);
    m.ld_mem_a(OAM_ENDERECO);
    // $2004 muda a sombra direto: buffer invalido, o proximo DMA
    // copia e reconverte mesmo se a fonte nao mudou.
    m.ld_r_imm(REG_A, 0xff);
    m.ld_mem_a(OAM_ASSINATURA);
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x11);
    m.ld_mem_a(VIDEO_SUJO);
    m.ret();
    m.rotulo("escrever_ppu_rolagem");
    m.ld_a_mem(PPU_ALTERNANCIA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "rolagem_y");
    // Loopy X: coarse X = valor>>3 em t bits0-4, x fino = valor&7.
    m.ld_a_mem(TEMP1);
    m.and_imm(0x07);
    m.ld_mem_a(PPU_X_FINO);
    m.ld_a_mem(PPU_T);
    m.and_imm(0xe0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.or_r(REG_B);
    m.ld_mem_a(PPU_T);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(PPU_ALTERNANCIA);
    m.call_rotulo("sincronizar_rolagem_loopy");
    m.call_rotulo("aplicar_rolagem_imediata");
    m.jp_rotulo("video_rolagem_suja_e_volta");
    m.rotulo("rolagem_y");
    // Loopy Y: coarse Y = valor>>3 em t bits5-9, fine Y = valor&7
    // em t bits12-14.
    m.ld_a_mem(PPU_T);
    m.and_imm(0x1f);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.and_imm(0xf8);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.or_r(REG_B);
    m.ld_mem_a(PPU_T);
    m.ld_a_mem(PPU_T + 1);
    m.and_imm(0x8c);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.and_imm(0x03);
    m.or_r(REG_B);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.and_imm(0x07);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.or_r(REG_B);
    m.ld_mem_a(PPU_T + 1);
    m.xor_r(REG_A);
    m.ld_mem_a(PPU_ALTERNANCIA);
    m.call_rotulo("sincronizar_rolagem_loopy");
    m.call_rotulo("aplicar_rolagem_imediata");
    m.jp_rotulo("video_rolagem_suja_e_volta");
    m.rotulo("escrever_ppu_endereco");
    m.ld_a_mem(PPU_ALTERNANCIA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "endereco_baixo");
    // Loopy: primeira escrita poe o byte alto em t (bit14 limpo).
    m.ld_a_mem(PPU_T + 1);
    m.and_imm(0x80);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(TEMP1);
    m.and_imm(0x3f);
    m.or_r(REG_B);
    m.ld_mem_a(PPU_T + 1);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(PPU_ALTERNANCIA);
    m.ret();
    m.rotulo("endereco_baixo");
    // Segunda escrita: t byte baixo e v = t. E assim que jogos
    // resetam a rolagem no meio do quadro (split por sprite 0):
    // escrever $2006=$20/$00 poe a origem no inicio da nametable.
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(PPU_T);
    m.ld_mem_a(PPU_ENDERECO);
    m.ld_a_mem(PPU_T + 1);
    m.and_imm(0x3f);
    m.ld_mem_a(PPU_ENDERECO + 1);
    m.xor_r(REG_A);
    m.ld_mem_a(PPU_ALTERNANCIA);
    m.call_rotulo("sincronizar_rolagem_loopy");
    m.call_rotulo("aplicar_rolagem_imediata");
    m.jp_rotulo("video_rolagem_suja_e_volta");

    // Deriva ROLAGEM_X/Y e ctrl bits0-1 do registrador t do loopy.
    m.rotulo("sincronizar_rolagem_loopy");
    // Etapa 7: cache do ultimo (t, x fino) sincronizado; o
    // manipulador reescreve a mesma rolagem todo quadro e a conta
    // completa custava ~370 T por escrita de $2000/$2005/$2006.
    m.ld_a_mem(PPU_T);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_T_CACHE);
    m.cp_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "sincronizar_calcula");
    m.ld_a_mem(PPU_T + 1);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_T_CACHE + 1);
    m.cp_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "sincronizar_calcula");
    m.ld_a_mem(PPU_X_FINO);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_T_CACHE + 2);
    m.cp_r(REG_B);
    m.ret_cond(COND_Z);
    m.rotulo("sincronizar_calcula");
    m.ld_a_mem(PPU_T);
    m.ld_mem_a(ROLAGEM_T_CACHE);
    m.ld_a_mem(PPU_T + 1);
    m.ld_mem_a(ROLAGEM_T_CACHE + 1);
    m.ld_a_mem(PPU_X_FINO);
    m.ld_mem_a(ROLAGEM_T_CACHE + 2);
    // ROLAGEM_X = ((t & 31) << 3) | x fino.
    m.ld_a_mem(PPU_T);
    m.and_imm(0x1f);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_X_FINO);
    m.or_r(REG_B);
    m.ld_mem_a(ROLAGEM_X);
    // ROLAGEM_Y = (coarse Y << 3) | fine Y; coarse Y = t bits5-9,
    // fine Y = t bits12-14.
    m.ld_a_mem(PPU_T);
    m.swap_r(REG_A);
    m.and_imm(0x0e);
    m.srl_r(REG_A); // t bits5-7
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_T + 1);
    m.and_imm(0x03);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.or_r(REG_B); // coarse Y
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_T + 1);
    m.swap_r(REG_A);
    m.and_imm(0x07); // fine Y
    m.or_r(REG_B);
    m.ld_mem_a(ROLAGEM_Y);
    // ctrl bits0-1 = t bits10-11.
    m.ld_a_mem(PPU_CTRL);
    m.and_imm(0xfc);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_T + 1);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.and_imm(0x03);
    m.or_r(REG_B);
    m.ld_mem_a(PPU_CTRL);
    m.ret();
    m.rotulo("video_sujo_e_volta");
    m.ld_hl_imm(VIDEO_SUJO);
    m.set_r(0, REG_HL);
    m.ret();
    m.rotulo("video_rolagem_suja_e_volta");
    m.ld_hl_imm(VIDEO_SUJO);
    m.set_r(1, REG_HL);
    m.ret();

    // Escrita de $2007 no endereco VRAM atual, com incremento.
    m.rotulo("escrever_ppu_dados");
    // Etapa 7: preserva BC/DE (estado residente) no caminho de
    // nametable usando A/HL e TEMP2/TEMP3; o shim vira salto de
    // cauda. Sombra, faixa, atributo e lista de sujos inline, sem
    // call para carregar/incrementar endereco nem para a sombra:
    // a cadeia custava ~675 T por escrita nas transicoes.
    m.ld_a_mem(PPU_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "escrever_dados_chr");
    m.cp_imm(0x3f);
    m.jp_cond_rotulo(COND_NC, "escrever_dados_paleta");
    // Sombra da nametable em HL: fisica*4 + (H & 3) + $D0 no byte
    // alto, L igual; banco WRAM de video selecionado.
    m.ld_r_r(REG_A, REG_H);
    match config.espelhamento {
        Espelhamento::Horizontal => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::Vertical => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::QuatroTelas => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x03);
        }
    }
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x03);
    m.ld_r_r(REG_H, REG_A);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.add_a_r(REG_H);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_a_mem(TEMP1);
    m.cp_r(REG_HL);
    m.jp_cond_rotulo(COND_Z, "escrever_dados_mesmo_byte");
    // Byte mudou: so agora classifica faixa/atributo (etapa 11).
    // O jogo reescreve o placar inteiro a cada quadro; classificar
    // escrita igual era custo sem efeito, porque as marcas do
    // TEMP3 so eram aplicadas neste caminho e o bit de atributo
    // do VIDEO_SUJO so precisa nascer quando o atributo muda.
    // HL (sombra) fica na pilha; o endereco original ainda esta
    // em PPU_ENDERECO, que so incrementa no fim da escrita.
    m.push_hl();
    m.ld_a_mem(PPU_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.ld_r_r(REG_H, REG_A);
    // Marcas da faixa em TEMP3 (etapa 11): bit7 = recontar a
    // decisao, bits0-5 = mascara de linhas de FAIXA_CONTEUDO_SUJO
    // (3-5 nos bits0-2, 9-11 nos bits3-5), bit6 = atributo. So
    // valem se o byte mudar: o jogo reescreve o placar inteiro a
    // cada quadro e recontar/renderizar por escrita igual custava
    // ~14% dos ciclos da partida. Linhas 3-5 = offset $60-$BF
    // (fonte do HUD); linhas 9-13 = offset $120-$1BF, fonte
    // 9-11 = $120-$17F (12-13 so recontam, sem linha na faixa).
    // A faixa de offset vale para qualquer nametable, como antes:
    // escrita na NT vizinha marca a linha a toa, nunca a menos.
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo
        && !(config.hud_linha == 3 && config.logo_linha == 9)
    {
        // Classificacao generica pelas linhas resolvidas no PC:
        // B = linha da nametable (0-29) do endereco de escrita.
        m.ld_a_mem(PPU_ENDERECO + 1);
        m.and_imm(0x03);
        for _ in 0..3 {
            m.add_a_r(REG_A);
        }
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(PPU_ENDERECO);
        for _ in 0..5 {
            m.srl_r(REG_A);
        }
        m.or_r(REG_B);
        m.ld_r_r(REG_B, REG_A);
        m.xor_r(REG_A);
        m.ldh_imm_a((TEMP3 & 0xff) as u8);
        for (linha, marca) in [
            (config.hud_linha, 0x81u8),
            (config.hud_linha + 1, 0x82),
            (config.hud_linha + 2, 0x84),
            (config.logo_linha, 0x88),
            (config.logo_linha + 1, 0x90),
            (config.logo_linha + 2, 0xa0),
            (config.logo_linha + 3, 0x80),
            (config.logo_linha + 4, 0x80),
        ] {
            m.ld_r_r(REG_A, REG_B);
            m.cp_imm(linha);
            m.jr_cond_rotulo(COND_NZ, &format!("escrever_dados_refluxo_nao_{linha}"));
            m.ld_r_imm(REG_A, marca);
            m.ldh_imm_a((TEMP3 & 0xff) as u8);
            m.jr_rotulo("escrever_dados_faixa_limpa");
            m.rotulo(&format!("escrever_dados_refluxo_nao_{linha}"));
        }
        m.jr_rotulo("escrever_dados_faixa_limpa");
    } else {
    m.xor_r(REG_A);
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x03);
    m.jr_cond_rotulo(COND_Z, "escrever_dados_faixa_baixa");
    m.cp_imm(1);
    m.jr_cond_rotulo(COND_NZ, "escrever_dados_faixa_limpa");
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0x20);
    m.jr_cond_rotulo(COND_C, "escrever_dados_faixa_limpa");
    m.cp_imm(0xc0);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_limpa");
    m.cp_imm(0x80);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_conta");
    m.cp_imm(0x60);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_linha11");
    m.cp_imm(0x40);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_linha10");
    m.ld_r_imm(REG_A, 0x88); // conta + linha 9
    m.jr_rotulo("escrever_dados_faixa_grava");
    m.rotulo("escrever_dados_faixa_linha10");
    m.ld_r_imm(REG_A, 0x90); // conta + linha 10
    m.jr_rotulo("escrever_dados_faixa_grava");
    m.rotulo("escrever_dados_faixa_linha11");
    m.ld_r_imm(REG_A, 0xa0); // conta + linha 11
    m.jr_rotulo("escrever_dados_faixa_grava");
    m.rotulo("escrever_dados_faixa_conta");
    m.ld_r_imm(REG_A, 0x80); // linhas 12-13: so reconta
    m.jr_rotulo("escrever_dados_faixa_grava");
    m.rotulo("escrever_dados_faixa_baixa");
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0x60);
    m.jr_cond_rotulo(COND_C, "escrever_dados_faixa_limpa");
    m.cp_imm(0xc0);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_limpa");
    m.cp_imm(0xa0);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_linha5");
    m.cp_imm(0x80);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_faixa_linha4");
    m.ld_r_imm(REG_A, 0x81); // conta + linha 3
    m.jr_rotulo("escrever_dados_faixa_grava");
    m.rotulo("escrever_dados_faixa_linha4");
    m.ld_r_imm(REG_A, 0x82); // conta + linha 4
    m.jr_rotulo("escrever_dados_faixa_grava");
    m.rotulo("escrever_dados_faixa_linha5");
    m.ld_r_imm(REG_A, 0x84); // conta + linha 5
    m.rotulo("escrever_dados_faixa_grava");
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    }
    m.rotulo("escrever_dados_faixa_limpa");
    // Area de atributos ($x3C0-$x3FF): marca para recopiar
    // atributos e invalida o conteudo da faixa.
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0xc0);
    m.jr_cond_rotulo(COND_C, "escrever_dados_classificado");
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x03);
    m.cp_imm(3);
    m.jr_cond_rotulo(COND_NZ, "escrever_dados_classificado");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x04);
    m.ld_mem_a(VIDEO_SUJO);
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.or_imm(0x40); // atributo: todas as linhas do sabor
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    m.rotulo("escrever_dados_classificado");
    m.pop_hl();
    // Byte mudou: registra o tile na lista da janela incremental
    // (vx, vy virtuais). Area de atributos nao entra (a copia de
    // atributos continua completa quando o bit2 suja).
    m.ld_a_mem(JANELA_SUJOS);
    m.cp_imm(48);
    m.jr_cond_rotulo(COND_NC, "escrever_dados_sujo_estouro");
    m.ldh_imm_a((TEMP2 & 0xff) as u8); // quantidade atual
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0xc0);
    m.jr_cond_rotulo(COND_C, "escrever_dados_sujo_grava");
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x03);
    m.cp_imm(3);
    m.jr_cond_rotulo(COND_Z, "escrever_dados_sujo_pronto"); // atributo
    m.rotulo("escrever_dados_sujo_grava");
    m.push_hl(); // sombra
    // HL = lista + 2*quantidade (lista nao cruza pagina).
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.add_a_r(REG_A);
    m.add_a_imm((JANELA_LISTA_SUJOS & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (JANELA_LISTA_SUJOS >> 8) as u8);
    // vx: coluna + (fisica&1)*32 nos espelhamentos com largura 64.
    m.ld_a_mem(PPU_ENDERECO);
    m.and_imm(0x1f);
    match config.espelhamento {
        Espelhamento::Horizontal => {}
        Espelhamento::Vertical | Espelhamento::QuatroTelas => {
            m.ldh_imm_a((TEMP2 & 0xff) as u8);
            m.ld_a_mem(PPU_ENDERECO + 1);
            m.bit_r(2, REG_A);
            m.jr_cond_rotulo(COND_Z, "escrever_dados_sujo_vx");
            m.ldh_a_imm((TEMP2 & 0xff) as u8);
            m.add_a_imm(32);
            m.ldh_imm_a((TEMP2 & 0xff) as u8);
            m.rotulo("escrever_dados_sujo_vx");
            m.ldh_a_imm((TEMP2 & 0xff) as u8);
        }
    }
    m.ld_hl_mais_a();
    // vy: linha + fisica*30 nos espelhamentos com altura 60.
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.and_imm(0x03);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_a_mem(PPU_ENDERECO);
    for _ in 0..5 {
        m.srl_r(REG_A);
    }
    m.push_hl();
    m.ld_r_r(REG_H, REG_A);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.or_r(REG_H);
    m.pop_hl();
    m.ldh_imm_a((TEMP2 & 0xff) as u8); // linha 0-29
    match config.espelhamento {
        Espelhamento::Vertical => {}
        Espelhamento::Horizontal | Espelhamento::QuatroTelas => {
            m.ld_a_mem(PPU_ENDERECO + 1);
            m.bit_r(3, REG_A);
            m.jr_cond_rotulo(COND_Z, "escrever_dados_sujo_vy");
            m.ldh_a_imm((TEMP2 & 0xff) as u8);
            m.add_a_imm(30);
            m.ldh_imm_a((TEMP2 & 0xff) as u8);
            m.rotulo("escrever_dados_sujo_vy");
        }
    }
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(JANELA_SUJOS);
    m.inc_r(REG_A);
    m.ld_mem_a(JANELA_SUJOS);
    m.pop_hl(); // sombra de volta
    m.jr_rotulo("escrever_dados_sujo_pronto");
    m.rotulo("escrever_dados_sujo_estouro");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(JANELA_SUJOS_ESTOURO);
    m.rotulo("escrever_dados_sujo_pronto");
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.bit_r(7, REG_A);
    m.jr_cond_rotulo(COND_Z, "escrever_dados_sem_conta");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.rotulo("escrever_dados_sem_conta");
    // Mascara de linhas (bits0-6 do TEMP3) entra no conteudo
    // sujo sem tocar BC/DE residentes nem HL (sombra).
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.and_imm(0x7f);
    m.jr_cond_rotulo(COND_Z, "escrever_dados_mesmo_byte");
    m.push_hl();
    m.ld_hl_imm(FAIXA_CONTEUDO_SUJO);
    m.or_r(REG_HL);
    m.ld_r_r(REG_HL, REG_A);
    m.pop_hl();
    m.rotulo("escrever_dados_mesmo_byte");
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.jp_rotulo("escrever_dados_fim");
    m.rotulo("escrever_dados_chr");
    if config.tem_chr {
        // CHR ROM: escrita na pattern table e ignorada no hardware.
        m.jp_rotulo("escrever_dados_fim");
    } else {
        m.push_bc();
        m.push_de();
        m.call_rotulo("destino_chr_vram");
        m.ld_a_mem(TEMP1);
        m.ld_de_a();
        m.xor_r(REG_A);
        m.ldh_imm_a(0x4f);
        m.pop_de();
        m.pop_bc();
        m.jp_rotulo("escrever_dados_fim");
    }
    m.rotulo("escrever_dados_paleta");
    m.push_bc();
    m.push_de();
    m.call_rotulo("indice_paleta");
    // PALETA = $C820: o byte baixo entra na soma, senao o indice
    // cai em $C800+indice, em cima do estado da CPU (ESTADO_S!).
    m.ld_r_r(REG_B, REG_A); // B = slot 0-31
    m.add_a_imm((PALETA & 0xff) as u8);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (PALETA >> 8) as u8);
    m.ld_a_mem(TEMP1);
    m.cp_r(REG_HL);
    m.jp_cond_rotulo(COND_Z, "escrever_dados_paleta_fim"); // mesma cor: nada suja
    m.ld_r_r(REG_HL, REG_A);
    // Slot sujo na mascara (a ISR so escreve cores mudadas) e
    // faixa invalidada: a paleta do respiro opaco e os atributos
    // da faixa dependem das cores (etapa 5).
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x08);
    m.ld_mem_a(VIDEO_SUJO);
    m.ld_r_imm(REG_A, 0x7f); // paleta nova: compara tudo
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7); // cor1/backdrop podem ter trocado de lado
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x08);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "paleta_slot_sujo");
    // Backdrop novo: cor 0 de todas as paletas muda junto.
    for i in 0..4u16 {
        m.ld_a_mem(PALETA_SUJA_MASK + i);
        m.or_imm(0x11);
        m.ld_mem_a(PALETA_SUJA_MASK + i);
    }
    m.rotulo("paleta_slot_sujo");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(TEMP2); // slot, para a sombra RGB555
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_C, REG_A); // C = byte da mascara
    m.ld_r_r(REG_A, REG_B);
    m.and_imm(0x07);
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_imm(REG_A, 1);
    m.rotulo("paleta_mascara_desloca");
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.jp_cond_rotulo(COND_Z, "paleta_mascara_pronta");
    m.add_a_r(REG_A);
    m.dec_r(REG_B);
    m.jp_rotulo("paleta_mascara_desloca");
    m.rotulo("paleta_mascara_pronta");
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(PALETA_SUJA_MASK);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.or_r(REG_B);
    m.ld_r_r(REG_HL, REG_A);
    // Sombra RGB555 pre-computada (a ISR so copia 2 bytes). Cinza do
    // $2001 mascara o indice para a linha de brilho ($x0/$x8... vira
    // $00/$10/$20/$30) e a enfase atenua a cor ja convertida.
    m.ld_a_mem(TEMP1);
    m.and_imm(0x3f);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(PALETA_ENFASE);
    m.bit_r(0, REG_A);
    m.jr_cond_rotulo(COND_Z, "paleta_escrita_sem_cinza");
    m.ld_r_r(REG_A, REG_E);
    m.and_imm(0x30);
    m.ld_r_r(REG_E, REG_A);
    m.rotulo("paleta_escrita_sem_cinza");
    m.ld_r_r(REG_A, REG_E);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0);
    m.add_hl_hl();
    m.ld_de_rotulo("paleta_rgb555");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_B, REG_A);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_C, REG_A);
    m.call_rotulo("paleta_aplicar_enfase");
    m.ld_a_mem(TEMP2);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(PALETA_RGB_SOMBRA);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_B);
    m.ld_hl_mais_a();
    m.ld_r_r(REG_A, REG_C);
    m.ld_r_r(REG_HL, REG_A);
    m.rotulo("escrever_dados_paleta_fim");
    m.pop_de();
    m.pop_bc();
    m.rotulo("escrever_dados_fim");
    // Etapa 11: bit sujo e incremento do endereco na memoria,
    // sem carregar/gravar o par inteiro a cada escrita.
    m.ld_hl_imm(VIDEO_SUJO);
    m.set_r(0, REG_HL);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(2, REG_A);
    m.jr_cond_rotulo(COND_NZ, "escrever_dados_inc32");
    m.ld_hl_imm(PPU_ENDERECO);
    m.inc_r(REG_HL);
    m.ret_cond(COND_NZ);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.inc_r(REG_A);
    m.and_imm(0x3f);
    m.ld_r_r(REG_HL, REG_A);
    m.ret();
    m.rotulo("escrever_dados_inc32");
    m.ld_hl_imm(PPU_ENDERECO);
    m.ld_r_r(REG_A, REG_HL);
    m.add_a_imm(32);
    m.ld_hl_mais_a();
    m.ret_cond(COND_NC);
    m.ld_r_r(REG_A, REG_HL);
    m.inc_r(REG_A);
    m.and_imm(0x3f);
    m.ld_r_r(REG_HL, REG_A);
    m.ret();
}

fn montar_lote_vram(m: &mut Montador, config: ConfigRuntime) {
    // Lote de VRAM (etapa 10, equivalencia nativa): os lacos de
    // upload do jogo (STA $2007 repetido com contador) viram uma
    // rotina em bloco. Cada escrita individual custava ~675 T de
    // shim mais o laco rebaixado; nas transicoes isso era milhoes
    // de T num quadro so. O lote escreve direto na sombra da
    // nametable, em pedacos de ate 256 bytes sem cruzar pagina, e
    // marca os sujos de forma grossa (janela inteira, atributos,
    // faixa): a apresentacao recopia mais, a imagem final e a
    // mesma. Fora da nametable ou com incremento de 32, cai no
    // caminho individual (escrever_ppu_dados), byte a byte.
    //
    // preencher_vram: A = quantidade (0 = 256), TEMP1 = byte.
    // copiar_vram_ram: A = quantidade (0 = 256), DE = fonte na
    // RAM do GBC; devolve A = ultimo byte copiado (o A final do
    // laco original). As duas preservam BC/DE residentes.
    m.rotulo("preencher_vram");
    m.ld_mem_a(LOTE_RESTANTE);
    m.xor_r(REG_A);
    m.ld_mem_a(LOTE_MODO);
    m.jp_rotulo("lote_vram");
    m.rotulo("copiar_vram_ram");
    m.ld_mem_a(LOTE_RESTANTE);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(LOTE_MODO);
    m.rotulo("lote_vram");
    m.push_bc();
    m.push_de(); // DE = fonte (copia) preservado na saida
    // Upload pequeno (< 64 bytes) nao compensa o bloco: as marcas
    // grossas forcariam recopiar janela e faixa inteiras na
    // apresentacao, mais caro que o shim byte a byte com a lista
    // incremental de sujos e o salto de byte igual. Bit1 do modo
    // forca o caminho individual ate o fim deste lote.
    m.ld_a_mem(LOTE_RESTANTE);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "lote_pedaco"); // 256: bloco
    m.cp_imm(64);
    m.jr_cond_rotulo(COND_NC, "lote_pedaco");
    m.ld_a_mem(LOTE_MODO);
    m.or_imm(0x02);
    m.ld_mem_a(LOTE_MODO);
    m.rotulo("lote_pedaco");
    m.ld_a_mem(LOTE_MODO);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_NZ, "lote_individual");
    // Elegivel para bloco? Incremento 1 e endereco na nametable.
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(2, REG_A);
    m.jp_cond_rotulo(COND_NZ, "lote_individual");
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "lote_individual");
    m.cp_imm(0x3f);
    m.jp_cond_rotulo(COND_NC, "lote_individual");
    // Marcas finas por intervalo depois do pedaco calculado
    // (etapa 11): atributo/faixa so sujam se o pedaco toca a area.
    // B = pedaco = min(restante, 256 - L do endereco).
    m.ld_a_mem(PPU_ENDERECO);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "lote_limite_256");
    m.ld_r_r(REG_B, REG_A);
    m.xor_r(REG_A);
    m.sub_r(REG_B);
    m.ld_r_r(REG_B, REG_A); // B = 256 - L (1..255)
    m.jr_rotulo("lote_limite_pronto");
    m.rotulo("lote_limite_256");
    m.ld_r_imm(REG_B, 0); // 256
    m.rotulo("lote_limite_pronto");
    // Limite 256 (B=0) com restante menor que 256: o pedaco e o
    // restante. Sem isto, restante - 0 nunca zera e o lote repete
    // copias de 256 bytes para sempre (travamento da partida).
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_NZ, "lote_limite_normal");
    m.ld_a_mem(LOTE_RESTANTE);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "lote_pedaco_pronto"); // 256 de 256
    m.ld_r_r(REG_B, REG_A);
    m.jr_rotulo("lote_pedaco_pronto");
    m.rotulo("lote_limite_normal");
    m.ld_a_mem(LOTE_RESTANTE);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "lote_pedaco_pronto"); // restante 256
    m.cp_r(REG_B);
    m.jr_cond_rotulo(COND_NC, "lote_pedaco_pronto");
    m.ld_r_r(REG_B, REG_A); // pedaco = restante
    m.rotulo("lote_pedaco_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(VIDEO_TEMP2); // pedaco, para avancar o endereco
    // Marcas finas do pedaco [endereco, endereco+pedaco), dentro
    // da pagina: bit0 sempre; bit2 so tocando atributos
    // ($x3C0-$x3FF); faixa so tocando as linhas fonte 3-5
    // ($2060-$20BF) ou 9-13 ($2120-$21BF). A janela continua
    // estourando a lista incremental (sem lista, sem copia fina).
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x01);
    m.ld_mem_a(VIDEO_SUJO);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(JANELA_SUJOS_ESTOURO);
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.and_imm(0x03);
    m.cp_imm(3);
    m.jr_cond_rotulo(COND_NZ, "lote_marca_faixa");
    m.ld_a_mem(PPU_ENDERECO);
    m.add_a_r(REG_B);
    m.jr_cond_rotulo(COND_C, "lote_marca_atributo");
    m.cp_imm(0xc1);
    m.jr_cond_rotulo(COND_C, "lote_marca_faixa");
    m.rotulo("lote_marca_atributo");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x04);
    m.ld_mem_a(VIDEO_SUJO);
    // Atributo fonte da faixa pode ter mudado: bit6 da mascara
    // (todas as linhas do sabor) e opaco forcado (etapa 11).
    m.ld_a_mem(FAIXA_CONTEUDO_SUJO);
    m.or_imm(0x40);
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.jr_rotulo("lote_marcas_prontas");
    m.rotulo("lote_marca_faixa");
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.and_imm(0x03);
    m.cp_imm(2);
    m.jr_cond_rotulo(COND_NC, "lote_marcas_prontas");
    // Limiar do inicio da faixa nesta pagina: $60 (linhas 3-5) ou
    // $20 (linhas 9-13); TEMP2 da HRAM guarda o limiar.
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "lote_faixa_limiar60");
    m.ld_r_imm(REG_A, 0x20);
    m.jr_rotulo("lote_faixa_limiar_pronto");
    m.rotulo("lote_faixa_limiar60");
    m.ld_r_imm(REG_A, 0x60);
    m.rotulo("lote_faixa_limiar_pronto");
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_a_mem(PPU_ENDERECO);
    m.cp_imm(0xc0);
    m.jr_cond_rotulo(COND_NC, "lote_marcas_prontas");
    m.add_a_r(REG_B);
    m.jr_cond_rotulo(COND_C, "lote_marca_faixa_sim");
    m.ld_r_r(REG_L, REG_A);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.cp_r(REG_L);
    m.jr_cond_rotulo(COND_NC, "lote_marcas_prontas");
    m.rotulo("lote_marca_faixa_sim");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.ld_r_imm(REG_A, 0x7f); // lote nas linhas fonte: compara tudo
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.rotulo("lote_marcas_prontas");
    m.ld_a_mem(LOTE_RESTANTE);
    m.sub_r(REG_B);
    m.ld_mem_a(LOTE_RESTANTE);
    // HL = sombra do endereco atual (mesma conta do
    // escrever_ppu_dados): fisica*4 + (H & 3) + $D0, L igual.
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(PPU_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_H);
    match config.espelhamento {
        Espelhamento::Horizontal => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::Vertical => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::QuatroTelas => {
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x03);
        }
    }
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x03);
    m.ld_r_r(REG_H, REG_A);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.add_a_r(REG_H);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_a_mem(LOTE_MODO);
    m.and_imm(0x01);
    m.jr_cond_rotulo(COND_NZ, "lote_copia_pedaco");
    m.ld_a_mem(TEMP1);
    m.rotulo("lote_preenche");
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "lote_preenche");
    m.jr_rotulo("lote_pedaco_fim");
    m.rotulo("lote_copia_pedaco");
    m.ld_a_de();
    m.inc_de();
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "lote_copia_pedaco");
    m.ld_mem_a(TEMP1); // ultimo byte copiado
    m.rotulo("lote_pedaco_fim");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    // Avanca o endereco VRAM pelo pedaco (14 bits, como o fim do
    // escrever_ppu_dados).
    m.ld_a_mem(PPU_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(PPU_ENDERECO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(VIDEO_TEMP2);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_NZ, "lote_avanca_soma");
    m.inc_r(REG_H); // pedaco de 256: pagina seguinte, L continua 0
    m.jr_rotulo("lote_avanca_ok");
    m.rotulo("lote_avanca_soma");
    m.add_a_r(REG_L);
    m.ld_r_r(REG_L, REG_A);
    m.jr_cond_rotulo(COND_NC, "lote_avanca_ok");
    m.inc_r(REG_H);
    m.rotulo("lote_avanca_ok");
    m.ld_r_r(REG_A, REG_H);
    m.and_imm(0x3f);
    m.ld_mem_a(PPU_ENDERECO + 1);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(PPU_ENDERECO);
    m.ld_a_mem(LOTE_RESTANTE);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "lote_pedaco");
    m.jp_rotulo("lote_fim");
    // Caminho individual: byte a byte pelo shim de sempre.
    m.rotulo("lote_individual");
    m.ld_a_mem(LOTE_MODO);
    m.and_imm(0x01);
    m.jr_cond_rotulo(COND_Z, "lote_individual_escreve");
    m.ld_a_de();
    m.inc_de();
    m.ld_mem_a(TEMP1);
    m.rotulo("lote_individual_escreve");
    m.call_rotulo("escrever_ppu_dados");
    m.ld_a_mem(LOTE_RESTANTE);
    m.dec_r(REG_A);
    m.ld_mem_a(LOTE_RESTANTE);
    m.jp_cond_rotulo(COND_NZ, "lote_pedaco");
    m.rotulo("lote_fim");
    m.pop_de();
    m.pop_bc();
    m.ld_a_mem(TEMP1);
    m.ret();
}

fn montar_lote_ram(m: &mut Montador) {
    // Lote de RAM (etapa 10): lacos de copia/preenchimento na RAM
    // do NES viram rotina em bloco, com espelho de 2 KiB respeitado
    // byte a byte no cruzamento (custa pouco e nao erra).
    // copiar_ram: DE = fonte GBC, HL = destino GBC, B = quantidade
    // (0 = 256); devolve A = ultimo byte; preserva BC.
    m.rotulo("copiar_ram");
    m.push_bc();
    m.rotulo("copiar_ram_laco");
    m.ld_a_de();
    m.inc_de();
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.cp_imm(0xc8);
    m.jr_cond_rotulo(COND_NZ, "copiar_ram_fonte_ok");
    m.ld_r_imm(REG_D, 0xc0);
    m.rotulo("copiar_ram_fonte_ok");
    m.ld_r_r(REG_A, REG_C);
    m.ld_hl_mais_a();
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0xc8);
    m.jr_cond_rotulo(COND_NZ, "copiar_ram_destino_ok");
    m.ld_r_imm(REG_H, 0xc0);
    m.rotulo("copiar_ram_destino_ok");
    m.ld_r_r(REG_A, REG_C);
    m.dec_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "copiar_ram_laco");
    m.pop_bc();
    m.ret();
    // preencher_ram: HL = destino NES, B = quantidade (0 = 256),
    // TEMP1 = byte; preserva BC/DE. Fora da RAM, byte a byte pelo
    // escrever_memoria (mesmo efeito, sem atalho).
    m.rotulo("preencher_ram");
    m.push_bc();
    m.push_de();
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x20);
    m.jr_cond_rotulo(COND_NC, "preencher_ram_individual");
    m.and_imm(0x07);
    m.or_imm(0xc0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(TEMP1);
    m.rotulo("preencher_ram_laco");
    m.ld_hl_mais_a();
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0xc8);
    m.jr_cond_rotulo(COND_NZ, "preencher_ram_ok");
    m.ld_r_imm(REG_H, 0xc0);
    m.rotulo("preencher_ram_ok");
    m.ld_r_r(REG_A, REG_C);
    m.dec_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "preencher_ram_laco");
    m.jp_rotulo("preencher_ram_fim");
    m.rotulo("preencher_ram_individual");
    m.ld_a_mem(TEMP1);
    m.call_rotulo("escrever_memoria");
    m.inc_hl();
    m.dec_r(REG_B);
    m.jr_cond_rotulo(COND_NZ, "preencher_ram_individual");
    m.rotulo("preencher_ram_fim");
    m.pop_de();
    m.pop_bc();
    m.ret();
}

fn montar_video(m: &mut Montador, config: ConfigRuntime) {
    // Aplica o estado da PPU do NES no GBC uma vez por quadro, na
    // fronteira do opcode apos o VBlank: LCDC, rolagem fina, paletas,
    // OAM convertida e a janela visivel das nametables (tiles e
    // atributos) copiada para o mapa $9800.
    m.rotulo("aplicar_video");
    m.ld_a_mem(QUADRO);
    m.inc_r(REG_A);
    m.ld_mem_a(QUADRO);
    m.jp_cond_rotulo(COND_NZ, "video_quadro_ok");
    m.ld_a_mem(QUADRO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(QUADRO + 1);
    m.rotulo("video_quadro_ok");
    m.ld_a_mem(VIDEO_SUJO);
    m.ld_r_r(REG_C, REG_A);
    // Com bit estrutural/OAM ja sujo, a checagem do caminho
    // completo (apos decidir_hud) resolve; aqui so quando nada
    // forcaria a apresentacao completa.
    m.and_imm(0x11);
    m.ld_r_r(REG_A, REG_C);
    m.jp_cond_rotulo(COND_NZ, "video_assinatura_ok");
    // Assinatura da OAM vencida (faixa ligou/desligou na ISR,
    // ctrl bits 3/5, $2004, DMA que copiou) forca apresentacao
    // com reconversao mesmo se o DMA pulou e nada mais sujou.
    m.call_rotulo("oam_assinatura_atual");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(OAM_ASSINATURA);
    m.cp_r(REG_B);
    m.ld_r_r(REG_A, REG_C);
    m.jp_cond_rotulo(COND_Z, "video_assinatura_ok");
    m.or_imm(0x11);
    m.rotulo("video_assinatura_ok");
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.ld_mem_a(VIDEO_SUJO_ATUAL);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_SUJO);
    // Mascara efetiva de apresentacao: a ultima com renderizacao
    // ligada, salvo desligamento sustentado (3 VBlanks sem ligar),
    // quando a sombra manda e a tela apaga de verdade.
    m.ld_a_mem(RENDER_DESLIGADO_VBLANKS);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NC, "video_mascara_sombra");
    m.ld_a_mem(MASCARA_LIGADA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "video_mascara_sombra");
    m.ld_mem_a(MASCARA_EFETIVA);
    m.jp_rotulo("video_mascara_pronta");
    m.rotulo("video_mascara_sombra");
    m.ld_a_mem(PPU_MASCARA);
    m.ld_mem_a(MASCARA_EFETIVA);
    m.bit_r(3, REG_A);
    m.jp_cond_rotulo(COND_NZ, "video_mascara_pronta");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(TELA_APAGADA);
    m.rotulo("video_mascara_pronta");
    // Render desligado sustentado (carregamento/troca de cena):
    // a faixa da cena anterior nao atravessa (etapa 5).
    m.ld_a_mem(RENDER_DESLIGADO_VBLANKS);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_C, "video_faixa_render_ok");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "video_faixa_render_ok");
    m.xor_r(REG_A);
    m.ld_mem_a(HUD_ATIVO);
    m.ld_mem_a(FAIXA_TRANSFERIDA);
    m.ld_mem_a(FAIXA_FALHANDO);
    m.ld_mem_a(SPLIT_VALIDO);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.rotulo("video_faixa_render_ok");
    // Faixa comprimida: decide antes do LCDC. decidir_hud varre as
    // linhas candidatas; so muda com escrita estrutural ou de
    // atributos, entao o caminho so-rolagem reusa a decisao.
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.and_imm(0x05);
    m.jp_cond_rotulo(COND_Z, "video_hud_decidido");
    m.call_rotulo("decidir_hud");
    m.rotulo("video_hud_decidido");
    // LCDC: ligado, mapa BG $9800, BG sempre ligado no GBC (BG
    // desligado no NES vira cor de fundo via paleta, nao branco);
    // sprites pela mascara efetiva; sprite 8x16 pelo ctrl bit5. Os
    // bits 5 (Window), 4 (tiles com/sem sinal) e 0 (prioridade
    // mestra do BG na faixa) sao do VBlank/STAT, que os mudam na
    // fronteira certa do quadro: preservar os tres aqui evita
    // virar o modo de tiles no meio do desenho. O RMW inteiro vai
    // com di/ei: sem isso o STAT em LY=24 podia cair entre a
    // leitura e a escrita e o valor velho restaurava Window+tiles
    // com sinal abaixo da faixa (banda garalhada, etapa 5).
    m.di();
    m.ldh_a_imm(0x40);
    m.and_imm(0x31);
    m.or_imm(0xc0); // LCD ligado, Window mapa $9C00
    m.ld_r_r(REG_B, REG_A);
    // Window largura toda: WX=7 (WX-7=0). WY por sabor: HUD 0,
    // logo 16. Escrever WY=0 aqui desfazia o WY da ISR.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "video_wy_topo");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_NZ, "video_wy_topo");
    m.ld_r_imm(REG_A, 16);
    m.jp_rotulo("video_wy_pronto");
    m.rotulo("video_wy_topo");
    m.xor_r(REG_A);
    m.rotulo("video_wy_pronto");
    m.ldh_imm_a(0x4a); // WY
    m.ld_r_imm(REG_A, 7);
    m.ldh_imm_a(0x4b); // WX
    m.ld_a_mem(MASCARA_EFETIVA);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_Z, "video_sem_sprites");
    m.ld_r_r(REG_A, REG_B);
    m.or_imm(0x02);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("video_sem_sprites");
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(5, REG_A);
    m.jp_cond_rotulo(COND_Z, "video_sprite_8x8");
    m.ld_r_r(REG_A, REG_B);
    m.or_imm(0x04);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("video_sprite_8x8");
    m.ld_r_r(REG_A, REG_B);
    m.ldh_imm_a(0x40);
    m.ei();
    // Com faixa ativa a rolagem base e zero por definicao da
    // decisao: a sombra pode estar na fase do split (rolagem da
    // pista) e amostrar isso aqui copiava a janela deslocada. O
    // split de meio de quadro continua pelo aplicar_rolagem_imediata
    // relativo a base zero.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "video_rolagem_fina");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x43); // SCX
    // Logo do titulo: SCY=0 acima da faixa (Konami), 32 abaixo
    // dela (copyright/menu). Escrever SCY=0 no meio do quadro
    // desfazia o deslocamento da ISR de STAT.
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_NZ, "video_scy_zero");
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(if config.apresentacao == ModoApresentacaoRuntime::Refluxo { 48 } else { 40 });
    m.jp_cond_rotulo(COND_C, "video_scy_zero");
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_NC, "video_scy_zero"); // VBlank: volta a 0
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.ldh_a_imm(0x44);
        m.cp_imm(64);
        m.ld_r_imm(REG_A, 32);
        m.jp_cond_rotulo(COND_C, "video_logo_scy_pronto");
        m.ld_r_imm(REG_A, 40);
        m.rotulo("video_logo_scy_pronto");
    } else {
        m.ld_r_imm(REG_A, 40);
    }
    m.ldh_imm_a(0x42); // SCY
    m.jp_rotulo("video_origem_igual");
    m.rotulo("video_scy_zero");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x42); // SCY
    m.jp_rotulo("video_origem_igual");
    m.rotulo("video_rolagem_fina");
    // Rolagem fina; a parte grossa ja foi para a copia da janela.
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.ld_a_mem(ROLAGEM_X);
    m.jp_cond_rotulo(COND_Z, "video_rolagem_x");
    m.add_a_imm(0); // a soma de 256 nao muda o byte; o tile inicial muda
    m.rotulo("video_rolagem_x");
    m.and_imm(0x07);
    m.ldh_imm_a(0x43);
    m.ld_a_mem(ROLAGEM_Y);
    m.and_imm(0x07);
    m.ldh_imm_a(0x42);
    // So rolagem mudou: SCX/SCY bastam, sem recopiar a janela inteira.
    // A origem em tiles continua a da base enquanto o jogo nao cruzar
    // um tile; cruzando, a proxima escrita estrutural recopiar. Para
    // nao perder o cruzamento, comparamos a origem com a base.
    m.call_rotulo("origem_mudou");
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "video_origem_igual");
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.or_imm(0x04);
    m.ld_mem_a(VIDEO_SUJO_ATUAL);
    m.jp_rotulo("video_completo");
    m.rotulo("video_origem_igual");
    // Transicao do HUD (ligou ou desligou) exige apresentacao
    // completa: o caminho rapido so mudaria o LCDC, sem copiar nem
    // transferir a faixa, e a Window mostraria o mapa velho.
    m.ld_a_mem(HUD_ATIVO);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(HUD_APRESENTADO);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "video_completo");
    // So rolagem (bit1) ou OAM (bit4, ja convertida acima quando
    // a assinatura muda) nao precisam da apresentacao completa.
    // Atributo (bit2) e paleta (bit3) precisam: o retorno antigo
    // olhava so o bit0 estrutural e descartava sujeira so-de-
    // atributo ja com o VIDEO_SUJO limpo na entrada -- a troca de
    // cena do mapa ANTARCTICA subia os atributos byte a byte sem
    // bit0, a pendencia se perdia e o continente ficava com os
    // atributos do titulo (laranja, rota amarela, moldura ciano)
    // a cena inteira (etapa 15, relato de cor/mapa no CGB-001).
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.and_imm(0x1d); // estrutural | atributo | paleta | OAM
    m.ret_cond(COND_Z);
    m.rotulo("video_completo");
    // Com NMI na fila (logica atrasada), preparar a apresentacao
    // completa a cada quadro de logica e desperdicio: so o ultimo
    // buffer e exibido no VBlank. Se apresentamos ha menos de 3
    // VBlanks, pula a preparacao (janela/HUD/OAM) devolvendo os
    // bits sujos para a proxima; LCDC e rolagem fina acima ja foram
    // aplicados, entao o movimento continua suave e so o conteudo
    // dos tiles repete por ate 2 quadros do GBC. A logica nao muda.
    m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
    m.and_imm(0x3f);
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_C, "video_prepara_completo");
    m.ld_a_mem(VBLANK_TOTAL);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_ULTIMO_VBLANK);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.sub_r(REG_C);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NC, "video_prepara_completo");
    m.ld_a_mem(VIDEO_SUJO);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.or_r(REG_B);
    m.ld_mem_a(VIDEO_SUJO);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        // Contador sem adiamento (etapa 12): mesmo pulando a
        // preparacao completa sob backlog, o HUD refluido e barato
        // e atualiza para o proximo VBlank (meta <= 2 VBlanks).
        m.ld_a_mem(FAIXA_LINHA);
        m.cp_imm(config.logo_linha);
        m.jp_cond_rotulo(COND_Z, "video_skip_refluxo_fim");
        m.ld_a_mem(FAIXA_CONTEUDO_SUJO);
        m.and_imm(0x02); // so a linha do contador no skip
        m.jp_cond_rotulo(COND_Z, "video_skip_refluxo_fim");
        m.call_rotulo("refluxo_contador_direto");
        m.ld_a_mem(HUD_ATIVO);
        m.or_r(REG_A);
        m.jp_cond_rotulo(COND_Z, "video_skip_refluxo_fim");
        m.ld_a_mem(FAIXA_PENDENTE);
        m.and_imm(0x0f);
        m.jp_cond_rotulo(COND_Z, "video_skip_refluxo_fim");
        m.ld_a_mem(APRESENTAR_BITS);
        m.or_imm(0x20);
        m.ld_mem_a(APRESENTAR_BITS);
        m.ld_r_imm(REG_A, 1);
        m.ld_mem_a(APRESENTAR_PENDENTE);
        m.rotulo("video_skip_refluxo_fim");
    }
    m.ret();
    m.rotulo("video_prepara_completo");
    // Registra a rolagem total desta copia: e a base do split de meio
    // de quadro (HUD fixo + area rolando, via sprite 0 ou temporizacao).
    m.ld_a_mem(ROLAGEM_X);
    m.ld_mem_a(ROLAGEM_BASE_X);
    m.xor_r(REG_A);
    m.ld_mem_a(ROLAGEM_BASE_X + 1);
    if config.espelhamento != Espelhamento::Horizontal {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "video_base_x_pronta");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(ROLAGEM_BASE_X + 1);
    }
    m.rotulo("video_base_x_pronta");
    m.ld_a_mem(ROLAGEM_Y);
    m.cp_imm(240);
    m.jp_cond_rotulo(COND_C, "video_base_y_ok");
    m.xor_r(REG_A);
    m.rotulo("video_base_y_ok");
    m.ld_mem_a(ROLAGEM_BASE_Y);
    m.xor_r(REG_A);
    m.ld_mem_a(ROLAGEM_BASE_Y + 1);
    if config.espelhamento != Espelhamento::Vertical {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "video_base_y_pronta");
    // +240 no total: soma com carry no byte alto.
    m.ld_a_mem(ROLAGEM_BASE_Y);
    m.add_a_imm(240);
    m.ld_mem_a(ROLAGEM_BASE_Y);
    m.jp_cond_rotulo(COND_NC, "video_base_y_pronta");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(ROLAGEM_BASE_Y + 1);
    }
    m.rotulo("video_base_y_pronta");
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_NZ, "video_oam_aplica");
    // decidir_hud acima pode ter trocado o modo depois da
    // checagem da entrada: reconverte e marca o bit4 para o
    // DMA FF46 da apresentacao incluir o buffer novo.
    m.call_rotulo("oam_assinatura_atual");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(OAM_ASSINATURA);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "video_oam_limpa");
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.or_imm(0x10);
    m.ld_mem_a(VIDEO_SUJO_ATUAL);
    m.rotulo("video_oam_aplica");
    m.call_rotulo("aplicar_oam");
    m.rotulo("video_oam_limpa");
    // Janela: prepara no buffer WRAM durante o quadro visivel e
    // transfere por GDMA no VBlank seguinte. Escrita direta em VRAM
    // durante o desenho e ignorada no hardware; desligar a LCD
    // deixava a tela branca; HDMA HBlank com espera travava o jogo.
    // Tiles e atributos preparados antes e transferidos no mesmo
    // VBlank: dois GDMA de 1 KiB cabem folgados nos ~4560 ciclos do
    // VBlank em velocidade dupla. Esperar dois VBlanks por
    // apresentacao (e apresentar a cada escrita em $2007) prendia o
    // jogo na inicializacao por dezenas de segundos.
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_MODO);
    m.call_rotulo("copiar_janela");
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.bit_r(2, REG_A);
    m.jp_cond_rotulo(COND_Z, "video_atributos_em_cache");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(VIDEO_MODO);
    m.call_rotulo("copiar_janela");
    m.rotulo("video_atributos_em_cache");
    // Faixa de HUD preparada nos buffers proprios, ainda durante o
    // quadro visivel, para transferir no mesmo VBlank da janela.
    // Etapa 11: com NMI na fila e o HUD ja apresentado, adia o
    // render da faixa para a proxima apresentacao sem backlog: as
    // marcas sujas ficam, o conteudo mais novo e renderizado uma
    // vez so (placar/tempo mudam mais devagar que a logica) e a
    // faixa antiga continua na Window por alguns quadros. Na
    // transicao do HUD (ligou/desligou) nunca adia.
    if config.apresentacao != ModoApresentacaoRuntime::Refluxo {
        m.ldh_a_imm((NMI_PENDENTE & 0xff) as u8);
        m.and_imm(0x3f);
        m.cp_imm(2);
        m.jp_cond_rotulo(COND_C, "video_faixa_prepara");
        m.ld_a_mem(HUD_ATIVO);
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(HUD_APRESENTADO);
        m.cp_r(REG_B);
        m.jp_cond_rotulo(COND_NZ, "video_faixa_prepara");
        m.jp_rotulo("video_faixa_adiada");
    }
    m.rotulo("video_faixa_prepara");
    m.call_rotulo("copiar_hud");
    m.rotulo("video_faixa_adiada");
    // Apresentacao assincrona: os buffers estao preparados; o GDMA,
    // as paletas e o DMA de OAM acontecem na interrupcao de VBlank
    // (rotina_vblank), sem prender a logica esperando o quadro do
    // GBC e sem transferir no meio do desenho (GDMA de atributos em
    // modo 3 corrompia a tela). Se a logica apresentar de novo antes
    // do VBlank, os buffers ja tem o quadro mais novo e os bits se
    // somam.
    m.ld_a_mem(APRESENTAR_BITS);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.or_r(REG_B);
    // Bit5 derivado no fim, a partir do pendente real da faixa
    // (antes copiar_hud setava no meio da copia e a ISR podia
    // consumir e perder a pendencia para sempre).
    m.res_r(5, REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "video_bit5_pronto");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0x0f);
    m.jp_cond_rotulo(COND_Z, "video_bit5_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.set_r(5, REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("video_bit5_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(APRESENTAR_BITS);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(APRESENTAR_PENDENTE);
    m.ld_a_mem(HUD_ATIVO);
    m.ld_mem_a(HUD_APRESENTADO);
    m.ld_a_mem(VBLANK_TOTAL);
    m.ld_mem_a(VIDEO_ULTIMO_VBLANK);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ret();

    m.rotulo("esperar_proximo_vblank");
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_C, "esperar_vblank_contador");
    m.cp_imm(151);
    m.ret_cond(COND_C);
    m.rotulo("esperar_vblank_contador");
    m.ld_a_mem(VBLANK_TOTAL);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("esperar_vblank_laco");
    m.halt();
    m.ld_a_mem(VBLANK_TOTAL);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "esperar_vblank_laco");
    m.ret();

    // transferir_janela_gdma: A = banco VRAM destino (0 tiles, 1 attrs).
    m.rotulo("transferir_janela_gdma");
    m.ldh_imm_a(0x4f);
    m.or_r(REG_A);
    m.ld_r_imm(REG_A, (JANELA_BUFFER >> 8) as u8);
    m.jp_cond_rotulo(COND_Z, "gdma_fonte_ok");
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    m.ld_r_imm(REG_A, (JANELA_ATRIBUTOS >> 8) as u8);
    m.rotulo("gdma_fonte_ok");
    m.ldh_imm_a(0x51);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x52);
    m.ld_r_imm(REG_A, 0x18);
    m.ldh_imm_a(0x53);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x54);
    m.ld_r_imm(REG_A, 37); // GDMA, 38 blocos: 19 linhas de 32 tiles
    m.ldh_imm_a(0x55);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();

    // transferir_hud_gdma: A = banco VRAM destino (0 tiles, 1 attrs).
    // Destino $9C00 (mapa da Window), 96 bytes = 6 blocos de GDMA.
    m.rotulo("transferir_hud_gdma");
    m.ldh_imm_a(0x4f);
    m.or_r(REG_A);
    m.ld_r_imm(REG_A, (HUD_BUFFER >> 8) as u8);
    m.jp_cond_rotulo(COND_Z, "gdma_hud_fonte_ok");
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    m.ld_r_imm(REG_A, (HUD_ATRIBUTOS >> 8) as u8);
    m.rotulo("gdma_hud_fonte_ok");
    m.ldh_imm_a(0x51);
    m.ld_r_imm(REG_A, (HUD_BUFFER & 0xff) as u8);
    m.ldh_imm_a(0x52);
    m.ld_r_imm(REG_A, 0x1c); // $9C00
    m.ldh_imm_a(0x53);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x54);
    m.ld_r_imm(REG_A, if config.apresentacao == ModoApresentacaoRuntime::Refluxo { 7 } else { 5 }); // GDMA: refluxo 8 blocos (4 linhas), comprimido 6
    m.ldh_imm_a(0x55);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();

    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        // transferir_refluxo_gdma: mapa+atributos so das linhas
        // destino pendentes (bits0-3), 32+32 bytes por linha.
        m.rotulo("transferir_refluxo_gdma");
        m.ld_a_mem(FAIXA_PENDENTE);
        m.ld_r_r(REG_C, REG_A);
        for linha in 0..4u16 {
            m.ld_r_r(REG_A, REG_C);
            m.bit_r(linha as u8, REG_A);
            m.jp_cond_rotulo(COND_Z, &format!("gdma_refluxo_sem_linha{linha}"));
            m.xor_r(REG_A);
            m.ldh_imm_a(0x4f);
            m.ld_r_imm(REG_A, ((HUD_BUFFER + linha * 32) >> 8) as u8);
            m.ldh_imm_a(0x51);
            m.ld_r_imm(REG_A, ((HUD_BUFFER + linha * 32) & 0xff) as u8);
            m.ldh_imm_a(0x52);
            m.ld_r_imm(REG_A, ((0x1c00 + linha * 32) >> 8) as u8);
            m.ldh_imm_a(0x53);
            m.ld_r_imm(REG_A, ((0x1c00 + linha * 32) & 0xff) as u8);
            m.ldh_imm_a(0x54);
            m.ld_r_imm(REG_A, 1); // 2 blocos: 32 bytes
            m.ldh_imm_a(0x55);
            m.ld_r_r(REG_A, REG_C);
            m.bit_r(5, REG_A);
            m.jp_cond_rotulo(COND_Z, &format!("gdma_refluxo_sem_attrs{linha}"));
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x4f);
            m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
            m.ldh_imm_a(0x70);
            m.ld_r_imm(REG_A, ((HUD_ATRIBUTOS + linha * 32) >> 8) as u8);
            m.ldh_imm_a(0x51);
            m.ld_r_imm(REG_A, ((HUD_ATRIBUTOS + linha * 32) & 0xff) as u8);
            m.ldh_imm_a(0x52);
            m.ld_r_imm(REG_A, ((0x1c00 + linha * 32) >> 8) as u8);
            m.ldh_imm_a(0x53);
            m.ld_r_imm(REG_A, ((0x1c00 + linha * 32) & 0xff) as u8);
            m.ldh_imm_a(0x54);
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x55);
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x70);
            m.rotulo(&format!("gdma_refluxo_sem_attrs{linha}"));
            m.rotulo(&format!("gdma_refluxo_sem_linha{linha}"));
        }
        m.xor_r(REG_A);
        m.ldh_imm_a(0x4f);
        m.ret();
    }

    // transferir_faixa_tiles_gdma: tiles comprimidos do banco 4 da
    // WRAM para $9000 da VRAM banco 0, so as linhas pendentes
    // (bits0-2 do FAIXA_PENDENTE, 320 bytes cada). So roda no
    // VBlank em que o conteudo da faixa mudou (bit5 da
    // apresentacao); digito do placar transfere uma linha so.
    m.rotulo("transferir_faixa_tiles_gdma");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.ld_r_r(REG_C, REG_A); // C = linhas pendentes (bits0-2)
    m.and_imm(0xf8);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f); // VRAM banco 0
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    for linha in 0..3u16 {
        // Linha `linha`: fonte FAIXA_TILES+linha*320, destino
        // $9000+linha*320 na VRAM (registradores de GDMA guardam o
        // destino sem o bit15: $1000+linha*320).
        m.ld_r_r(REG_A, REG_C);
        m.bit_r(linha as u8, REG_A);
        m.jp_cond_rotulo(COND_Z, &format!("gdma_faixa_sem_linha{linha}"));
        m.ld_r_imm(REG_A, ((FAIXA_TILES + linha * 320) >> 8) as u8);
        m.ldh_imm_a(0x51);
        m.ld_r_imm(REG_A, ((FAIXA_TILES + linha * 320) & 0xff) as u8);
        m.ldh_imm_a(0x52);
        m.ld_r_imm(REG_A, ((0x1000 + linha * 320) >> 8) as u8);
        m.ldh_imm_a(0x53);
        m.ld_r_imm(REG_A, ((0x1000 + linha * 320) & 0xff) as u8);
        m.ldh_imm_a(0x54);
        m.ld_r_imm(REG_A, 19); // GDMA, 20 blocos: uma linha de tiles
        m.ldh_imm_a(0x55);
        m.rotulo(&format!("gdma_faixa_sem_linha{linha}"));
    }
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();

    // hud_fisica: A = nametable fisica da base (ctrl bits0-1 com o
    // espelhamento aplicado), a mesma conta de janela_byte.
    m.rotulo("hud_fisica");
    match config.espelhamento {
        Espelhamento::Horizontal => {
            m.ld_a_mem(PPU_CTRL);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::Vertical => {
            m.ld_a_mem(PPU_CTRL);
            m.and_imm(0x01);
        }
        Espelhamento::QuatroTelas => {
            m.ld_a_mem(PPU_CTRL);
            m.and_imm(0x03);
        }
    }
    m.ret();

    // decidir_hud: faixa comprimida de 3 linhas na Window, em dois
    // sabores:
    // - HUD (linhas fonte 3-5): placar nas linhas 3-4 e a linha 5
    //   vazia como respiro abaixo da segunda linha de texto, que
    //   com a faixa de 16 px encostava no cenario e parecia cortada
    //   (Antarctic: 1P/HI/STAGE e TIME/REST/SPEED ocupam as colunas
    //   2-29, fora do corte centrado);
    // - logo (linhas fonte 9-11): faixa densa nas linhas 10-11, que
    //   o corte mostra no topo, estendendo-se para fora das colunas
    //   6-25, com as linhas 12-13 vazias abaixo e a linha 9 vazia
    //   como respiro acima (titulo do Antarctic: "Antarctic
    //   Adventure" nas colunas 4-27; sem o respiro o topo das
    //   letras colava na borda da tela e parecia cortado). Sem a
    //   faixa o logo perdia as pontas; com ela, as 32 colunas sao
    //   comprimidas para os 160 px da Window.
    // Etapa 6: sem portao de mascara/rolagem. A assinatura de
    // conteudo (HUD denso nas linhas 3-4 com a 5 quase vazia;
    // logo denso em 10-11 fora do corte com 12-13 vazias) ja e
    // especifica, e o conteudo da nametable nao muda com a fase
    // do split. O portao antigo (BG ligado e rolagem zero)
    // dependia de amostrar na fase do HUD: no PyBoy sempre
    // acertava, no CGB-001 real a fase deslocada fazia a
    // decisao falhar na partida e o HUD nunca aparecia (video
    // de Gabriel). Cena nova sem assinatura continua falhando
    // na contagem e a faixa expira pela histerese; render
    // desligado sustentado tambem desativa.
    m.rotulo("decidir_hud");
    if config.apresentacao == ModoApresentacaoRuntime::Desligada {
        m.xor_r(REG_A);
        m.ld_mem_a(HUD_ATIVO);
        m.ld_mem_a(FAIXA_TRANSFERIDA);
        m.ret();
    }
    // Sem escrita nas linhas candidatas desde a ultima contagem, a
    // decisao continua valendo: recontar 256 tiles a cada quadro
    // estrutural custava caro na partida.
    m.ld_a_mem(FAIXA_CONTA_SUJA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_conta");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_FALHAS);
    m.ld_mem_a(FAIXA_FALHANDO);
    m.ret();
    m.rotulo("faixa_conta");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    // Conta tiles nao-vazios: B=linhas 3-4, C=linha 5, D=linhas
    // 10-11, E=linhas 12-13, FAIXA_RASCUNHO=linhas 10-11 fora do
    // corte (colunas <6 ou >25). A linha 9 e so o respiro do logo:
    // entra na faixa como esta, sem contar para a decisao.
    // Etapa 7: laco especializado por linha, coluna derivada de
    // L&31, sem VIDEO_LINHA/VIDEO_COLUNA em memoria por tile.
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_RASCUNHO);
    m.ld_r_imm(REG_B, 0);
    m.ld_r_imm(REG_C, 0);
    m.ld_r_imm(REG_D, 0);
    m.ld_r_imm(REG_E, 0);
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.call_rotulo("hud_fisica");
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_L, (config.hud_linha as u16 * 32) as u8); // linha do HUD
    if config.hud_linha >= 8 {
        m.inc_r(REG_H);
    }
    // (rotulo, contador) das linhas simples em sequencia.
    for (rotulo, contador) in [
        ("faixa_conta_l3", REG_B),
        ("faixa_conta_l4", REG_B),
        ("faixa_conta_l5", REG_C),
    ] {
        let proximo = format!("{rotulo}_proximo");
        m.rotulo(rotulo);
        m.ld_a_hl_mais();
        m.or_r(REG_A);
        m.jr_cond_rotulo(COND_Z, &proximo);
        m.inc_r(contador);
        m.rotulo(&proximo);
        m.ld_r_r(REG_A, REG_L);
        m.and_imm(31);
        m.jr_cond_rotulo(COND_NZ, rotulo);
    }
    // Linhas 3-5 contadas: se o HUD ja passou (denso em 3-4, linha
    // 5 quase vazia), nao conta as linhas do logo.
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(16);
    m.jr_cond_rotulo(COND_C, "faixa_conta_logo_linhas");
    m.ld_r_r(REG_A, REG_C);
    m.cp_imm(5);
    m.jr_cond_rotulo(COND_NC, "faixa_conta_logo_linhas");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ld_r_imm(REG_A, config.hud_linha);
    m.jp_rotulo("faixa_ativa");
    m.rotulo("faixa_conta_logo_linhas");
    // Avanca do respiro do HUD para a primeira linha do logo.
    if config.hud_linha == 3 && config.logo_linha == 9 {
        m.ld_r_r(REG_A, REG_L);
        m.add_a_imm(128);
        m.ld_r_r(REG_L, REG_A);
        m.jr_cond_rotulo(COND_NC, "faixa_conta_l10");
        m.inc_r(REG_H);
    } else {
        m.ld_bc_imm(((config.logo_linha as i32 + 1 - (config.hud_linha as i32 + 3)) * 32) as u16);
        m.add_hl_bc();
    }
    for rotulo in ["faixa_conta_l10", "faixa_conta_l11"] {
        let proximo = format!("{rotulo}_proximo");
        let fora = format!("{rotulo}_fora");
        m.rotulo(rotulo);
        m.ld_a_hl_mais();
        m.or_r(REG_A);
        m.jr_cond_rotulo(COND_Z, &proximo);
        m.inc_r(REG_D);
        // Fora do corte: coluna (L-1)&31 < 6 ou > 25.
        m.ld_r_r(REG_A, REG_L);
        m.dec_r(REG_A);
        m.and_imm(31);
        m.cp_imm(6);
        m.jr_cond_rotulo(COND_C, &fora);
        m.cp_imm(26);
        m.jr_cond_rotulo(COND_C, &proximo);
        m.rotulo(&fora);
        m.ld_a_mem(FAIXA_RASCUNHO);
        m.inc_r(REG_A);
        m.ld_mem_a(FAIXA_RASCUNHO);
        m.rotulo(&proximo);
        m.ld_r_r(REG_A, REG_L);
        m.and_imm(31);
        m.jr_cond_rotulo(COND_NZ, rotulo);
    }
    for rotulo in ["faixa_conta_l12", "faixa_conta_l13"] {
        let proximo = format!("{rotulo}_proximo");
        m.rotulo(rotulo);
        m.ld_a_hl_mais();
        m.or_r(REG_A);
        m.jr_cond_rotulo(COND_Z, &proximo);
        m.inc_r(REG_E);
        m.rotulo(&proximo);
        m.ld_r_r(REG_A, REG_L);
        m.and_imm(31);
        m.jr_cond_rotulo(COND_NZ, rotulo);
    }
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    // HUD: denso nas linhas 3-4 e linha 5 quase vazia.
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(16);
    m.jp_cond_rotulo(COND_C, "faixa_tenta_logo");
    m.ld_r_r(REG_A, REG_C);
    m.cp_imm(5);
    m.jp_cond_rotulo(COND_NC, "faixa_tenta_logo");
    m.ld_r_imm(REG_A, config.hud_linha);
    m.jp_rotulo("faixa_ativa");
    m.rotulo("faixa_tenta_logo");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo && !config.logo_ativo {
        m.jp_rotulo("faixa_falhou");
    }
    if !config.tem_chr && config.apresentacao != ModoApresentacaoRuntime::Refluxo {
        // Sem CHR ROM nao ha de onde renderizar a compressao; o
        // logo fica no corte puro (o HUD usa a copia sem compressao).
        m.jp_rotulo("faixa_falhou");
    }
    m.ld_r_r(REG_A, REG_D);
    m.cp_imm(16);
    m.jp_cond_rotulo(COND_C, "faixa_falhou");
    m.ld_a_mem(FAIXA_RASCUNHO);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_C, "faixa_falhou");
    m.ld_r_r(REG_A, REG_E);
    m.cp_imm(5);
    m.jp_cond_rotulo(COND_NC, "faixa_falhou");
    m.ld_r_imm(REG_A, config.logo_linha);
    m.rotulo("faixa_ativa");
    // A = linha fonte candidata. Trava fisica/padrao/origem na
    // ativacao, na troca de faixa E quando qualquer valor travado
    // mudou (troca de nametable/pattern na troca de cena: antes a
    // mesma linha mantinha fisica/origem velhas indefinidamente).
    // A amostragem do split nao muda os valores candidatos porque
    // a decisao exige rolagem zero e le o ctrl da fase do HUD.
    m.ld_mem_a(VIDEO_TEMP);
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_FALHAS);
    m.ld_mem_a(FAIXA_FALHANDO);
    // Candidatos em FAIXA_LAYOUT_TEMP..+3: fisica, padrao, x0, y0.
    m.call_rotulo("hud_fisica");
    m.ld_mem_a(FAIXA_LAYOUT_TEMP);
    m.ld_a_mem(PPU_CTRL);
    m.and_imm(0x10);
    m.ld_mem_a(FAIXA_LAYOUT_TEMP + 1);
    m.ld_r_imm(REG_A, 6);
    m.ld_mem_a(FAIXA_LAYOUT_TEMP + 2);
    if config.espelhamento != Espelhamento::Horizontal {
        m.ld_a_mem(PPU_CTRL);
        m.bit_r(0, REG_A);
        m.jp_cond_rotulo(COND_Z, "faixa_x0_candidato");
        m.ld_r_imm(REG_A, 32 + 6);
        m.ld_mem_a(FAIXA_LAYOUT_TEMP + 2);
    }
    m.rotulo("faixa_x0_candidato");
    // Etapa 6 (titulo completo): origem Y do BG por sabor.
    // HUD: linha 10 (corte da pista, como antes). Logo: linha
    // 4, para o BG mostrar o Konami (linhas 5-6) acima da
    // faixa em WY=16 e copyright/menu abaixo com SCY=40.
    // Antes y0=10 cortava o Konami fora da tela.
    m.ld_a_mem(VIDEO_TEMP);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_Z, "faixa_y0_logo");
    m.ld_r_imm(REG_A, config.hud_linha + 7);
    m.jp_rotulo("faixa_y0_base");
    m.rotulo("faixa_y0_logo");
    m.ld_r_imm(REG_A, config.logo_linha.saturating_sub(5));
    m.rotulo("faixa_y0_base");
    m.ld_mem_a(FAIXA_LAYOUT_TEMP + 3);
    if config.espelhamento != Espelhamento::Vertical {
        m.ld_a_mem(PPU_CTRL);
        m.bit_r(1, REG_A);
        m.jp_cond_rotulo(COND_Z, "faixa_y0_candidato");
        m.ld_a_mem(FAIXA_LAYOUT_TEMP + 3);
        m.add_a_imm(30);
        m.ld_mem_a(FAIXA_LAYOUT_TEMP + 3);
    }
    m.rotulo("faixa_y0_candidato");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_trava");
    // Mesma faixa e mesmos valores travados: mantem.
    m.ld_a_mem(FAIXA_LINHA);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_TEMP);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_trava");
    for (travado, candidato) in [
        (FAIXA_FISICA, FAIXA_LAYOUT_TEMP),
        (FAIXA_PADRAO, FAIXA_LAYOUT_TEMP + 1),
        (FAIXA_X0, FAIXA_LAYOUT_TEMP + 2),
        (FAIXA_Y0, FAIXA_LAYOUT_TEMP + 3),
    ] {
        m.ld_a_mem(travado);
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(candidato);
        m.cp_r(REG_B);
        m.jp_cond_rotulo(COND_NZ, "faixa_trava");
    }
    m.ret();
    m.rotulo("faixa_trava");
    // Etapa 6: retrava da MESMA linha com a faixa ja ativa nao
    // apaga FAIXA_TRANSFERIDA. Candidatos fisica/padrao/x0/y0
    // amostrados na fase do split podem oscilar; zerar a
    // transferida a cada retrava apagava a Window ate a proxima
    // transferencia completar, e no hardware isso podia nao
    // acontecer nunca dentro da partida. Linha nova ou faixa
    // inativa continuam exigindo transferencia antes de ligar.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_trava_nova");
    m.ld_a_mem(FAIXA_LINHA);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_TEMP);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "faixa_trava_mesma");
    m.rotulo("faixa_trava_nova");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_TRANSFERIDA);
    m.rotulo("faixa_trava_mesma");
    m.ld_a_mem(VIDEO_TEMP);
    m.ld_mem_a(FAIXA_LINHA);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(HUD_ATIVO);
    m.ld_a_mem(FAIXA_LAYOUT_TEMP);
    m.ld_mem_a(FAIXA_FISICA);
    m.ld_a_mem(FAIXA_LAYOUT_TEMP + 1);
    m.ld_mem_a(FAIXA_PADRAO);
    m.ld_a_mem(FAIXA_LAYOUT_TEMP + 2);
    m.ld_mem_a(FAIXA_X0);
    m.ld_a_mem(FAIXA_LAYOUT_TEMP + 3);
    m.ld_mem_a(FAIXA_Y0);
    // Conteudo novo: re-renderiza, retransfere tudo e a Window so
    // volta quando a transferencia acontecer (ou neste VBlank).
    m.ld_r_imm(REG_A, 0x7f); // retrava: compara tudo
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_LAYOUT_VALIDO);
    m.ld_mem_a(SPLIT_VALIDO);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x0f);
    m.res_r(4, REG_A); // mapa reescreve: indices mudam com o sabor
    m.ld_mem_a(FAIXA_PENDENTE);
    m.ret();
    m.rotulo("faixa_falhou_condicao");
    // Falha por mascara/rolagem: quando as condicoes voltarem,
    // reconta (a decisao em cache pode estar vencida).
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_CONTA_SUJA);
    m.rotulo("faixa_falhou");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    // Histerese em VBlanks: registra o inicio da falha e mantem a
    // faixa; a ISR desativa apos 3 VBlanks se continuar falhando
    // (amostragem na fase do split dura 1 quadro; troca de cena
    // nao mantem a faixa velha alem disso).
    m.ld_a_mem(FAIXA_FALHANDO);
    m.or_r(REG_A);
    m.ret_cond(COND_NZ);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_FALHANDO);
    m.ld_a_mem(VBLANK_TOTAL);
    m.ld_mem_a(FAIXA_FALHA_DESDE);
    m.ret();

    // copiar_hud: prepara a faixa comprimida. Compara os 96 tiles
    // fonte e os 24 bytes de atributo com o cache; se nada mudou,
    // nao renderiza nem transfere (custo zero nos quadros comuns,
    // mesmo com o jogo reescrevendo o placar). Mudando, renderiza
    // os tiles de destino das linhas sujas (20 por linha, 60 no
    // total) a partir da CHR ROM e marca o bit5 da apresentacao
    // para o GDMA no VBlank. A linha de respiro (5 no HUD, 9 no
    // logo) e vazia e estatica: depois da primeira renderizacao o
    // cache dela nunca suja, entao o custo por quadro nao muda.
    m.rotulo("copiar_hud");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    if !config.tem_chr && config.apresentacao != ModoApresentacaoRuntime::Refluxo {
        m.jp_rotulo("copiar_hud_sem_chr");
    }
    // Handshake do buffer unico: enquanto prepara, a ISR nao
    // consome a pendencia da faixa (etapa 5).
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_PREPARANDO);
    // Paleta do respiro opaco: procura uma paleta de BG cuja cor 1
    // seja a cor de fundo. A linha de respiro usa essa paleta nos
    // atributos e pixels transparentes viram cor 1 na renderizacao
    // (faixa_respiro_opaco), escondendo sprites atras do BG como o
    // cenario opaco fazia no NES. Sem paleta assim, $FF e o respiro
    // fica transparente como antes.
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.ld_a_mem(FAIXA_PENDENTE);
        m.bit_r(4, REG_A);
        m.jp_cond_rotulo(COND_NZ, "faixa_respiro_busca_pronta");
    }
    m.ld_r_imm(REG_A, 0xff);
    m.ld_mem_a(FAIXA_RESPIRO_PALETA);
    m.ld_hl_imm(PALETA + 1);
    m.ld_r_imm(REG_B, 0);
    m.rotulo("faixa_respiro_busca");
    m.ld_a_mem(PALETA);
    m.cp_r(REG_HL);
    m.jp_cond_rotulo(COND_Z, "faixa_respiro_achou");
    for _ in 0..4 {
        m.inc_hl();
    }
    m.inc_r(REG_B);
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "faixa_respiro_busca");
    m.jp_rotulo("faixa_respiro_busca_pronta");
    m.rotulo("faixa_respiro_achou");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(FAIXA_RESPIRO_PALETA);
    m.rotulo("faixa_respiro_busca_pronta");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_SUJO);
    m.ld_mem_a(FAIXA_LINHA_SUJA);
    // Assinatura do cache: linha, fisica, padrao.
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_a_mem(FAIXA_CACHE + 120);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_suja_assinatura");
    m.ld_a_mem(FAIXA_CACHE + 121);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_FISICA);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_suja_assinatura");
    m.ld_a_mem(FAIXA_CACHE + 122);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_PADRAO);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "faixa_assinatura_ok");
    m.rotulo("faixa_suja_assinatura");
    m.ld_r_imm(REG_A, 7); // as 3 linhas sujas
    m.ld_mem_a(FAIXA_LINHA_SUJA);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x08); // atributos/mapa tambem vao no proximo GDMA
    m.ld_mem_a(FAIXA_PENDENTE);
    m.jp_rotulo("faixa_atualiza_cache");
    m.rotulo("faixa_assinatura_ok");
    // Sem escrita nas linhas fonte do sabor ativo desde a ultima
    // comparacao, o cache continua valendo (comparar 120 bytes
    // alternando bancos a cada apresentacao estrutural custava
    // caro na partida). Etapa 11: FAIXA_CONTEUDO_SUJO e mascara
    // de linhas; so as linhas marcadas do sabor ativo comparam, e
    // so esses bits (mais o de atributo) sao consumidos -- os do
    // outro sabor ficam, a retrava marca tudo de qualquer forma.
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_NZ, "faixa_compara_mascara_hud");
    m.ld_a_mem(FAIXA_CONTEUDO_SUJO);
    for _ in 0..3 {
        m.srl_r(REG_A); // linhas 9-11 -> bits0-2
    }
    m.ld_r_imm(REG_C, 0x87); // consome bits3-5 e o de atributo
    m.jp_rotulo("faixa_compara_mascara_pronta");
    m.rotulo("faixa_compara_mascara_hud");
    m.ld_a_mem(FAIXA_CONTEUDO_SUJO); // linhas 3-5 ja nos bits0-2
    m.ld_r_imm(REG_C, 0xb8); // consome bits0-2 e o de atributo
    m.rotulo("faixa_compara_mascara_pronta");
    m.and_imm(0x07);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_CONTEUDO_SUJO);
    m.bit_r(6, REG_A); // atributo: todas as linhas do sabor
    m.jp_cond_rotulo(COND_Z, "faixa_compara_mascara_ok");
    m.ld_r_imm(REG_B, 7);
    m.rotulo("faixa_compara_mascara_ok");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_sem_conteudo");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(FAIXA_COMPARA_MASCARA);
    m.ld_a_mem(FAIXA_CONTEUDO_SUJO);
    m.and_r(REG_C);
    m.ld_mem_a(FAIXA_CONTEUDO_SUJO);
    m.jp_rotulo("faixa_compara_linhas");
    m.rotulo("faixa_sem_conteudo");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_PREPARANDO);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();
    m.rotulo("faixa_compara_linhas");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("faixa_compara_linha");
    // Linha fora da mascara: fonte igual a do cache por
    // construcao (nenhuma escrita mudou byte dela desde a ultima
    // comparacao); pula tiles e atributos dela. A mascara anda
    // um bit por linha (carry = linha marcada).
    m.ld_a_mem(FAIXA_COMPARA_MASCARA);
    m.srl_r(REG_A);
    m.ld_mem_a(FAIXA_COMPARA_MASCARA);
    m.jp_cond_rotulo(COND_NC, "faixa_compara_proxima");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_SUJO);
    // Tiles da linha: HL = fonte na sombra (mapeamento por
    // linha, logo nao contiguo), DE = cache + linha*32.
    m.call_rotulo("faixa_fonte_tiles");
    m.ld_de_imm(FAIXA_CACHE);
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..5 {
        m.sla_r(REG_B); // B = linha*32
    }
    m.ld_r_r(REG_A, REG_E);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_E, REG_A);
    m.jp_cond_rotulo(COND_NC, "faixa_compara_tiles_de");
    m.inc_r(REG_D);
    m.rotulo("faixa_compara_tiles_de");
    m.ld_r_imm(REG_A, 2);
    m.ld_mem_a(FAIXA_SUJO); // 2 = comparando tiles (layout 28)
    m.ld_r_imm(REG_B, 32);
    m.call_rotulo("faixa_compara");
    m.ld_a_mem(FAIXA_SUJO);
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_Z, "faixa_compara_attrs");
    m.call_rotulo("faixa_marca_linha_suja");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_SUJO);
    m.rotulo("faixa_compara_attrs");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.ld_a_mem(FAIXA_RASCUNHO + 12);
        m.or_r(REG_A);
        m.jp_cond_rotulo(COND_NZ, "faixa_compara_proxima");
    }
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_SUJO);
    // Atributos fonte da linha: 8 bytes.
    m.call_rotulo("faixa_fonte_atributos");
    m.ld_de_imm(FAIXA_CACHE + 96);
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..3 {
        m.sla_r(REG_B); // B = linha*8
    }
    m.ld_r_r(REG_A, REG_E);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_E, REG_A);
    m.jp_cond_rotulo(COND_NC, "faixa_compara_attrs_de");
    m.inc_r(REG_D);
    m.rotulo("faixa_compara_attrs_de");
    m.ld_r_imm(REG_B, 8);
    m.call_rotulo("faixa_compara");
    m.ld_a_mem(FAIXA_SUJO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_compara_proxima");
    // Atributo mudou: a linha re-renderiza (paleta do quadrante) e
    // os atributos de destino sao recalculados/transferidos. Tile
    // sozinho (digito do placar) nao paga esse custo. O opaco da
    // linha inteira refaz: a paleta de destino pode ter mudado
    // tambem nos grupos com cache-hit.
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x08);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.call_rotulo("faixa_marca_linha_suja");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_OPACO_FORCA);
    m.or_r(REG_B);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.rotulo("faixa_compara_proxima");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_compara_linha");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_atualiza_cache");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_PREPARANDO);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();
    m.rotulo("faixa_atualiza_cache");
    // Mascara deslocavel das linhas sujas para a copia de
    // atributos abaixo (FAIXA_COMPARA_MASCARA esta morta aqui;
    // na assinatura divergente ela nem foi montada).
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.ld_mem_a(FAIXA_COMPARA_MASCARA);
    // Copia tiles e atributos fonte para o cache e a assinatura,
    // so das linhas sujas (a limpa ja esta igual no cache).
    // Fonte por linha (logo nao contiguo: 5,10,11).
    m.ld_de_imm(FAIXA_CACHE);
    for linha in 0..3u8 {
        m.ld_a_mem(FAIXA_LINHA_SUJA);
        m.bit_r(linha, REG_A);
        m.jp_cond_rotulo(COND_Z, &format!("faixa_copia_pula_linha{linha}"));
        m.ld_r_imm(REG_A, linha);
        m.ld_mem_a(VIDEO_LINHA);
        m.call_rotulo("faixa_fonte_tiles");
        m.ld_r_imm(REG_B, 32);
        m.call_rotulo("faixa_copia");
        m.jp_rotulo(&format!("faixa_copia_proxima_linha{linha}"));
        m.rotulo(&format!("faixa_copia_pula_linha{linha}"));
        // Linha limpa: DE avanca 32 sem copiar.
        m.ld_r_r(REG_A, REG_E);
        m.add_a_imm(32);
        m.ld_r_r(REG_E, REG_A);
        m.jp_cond_rotulo(COND_NC, &format!("faixa_copia_proxima_linha{linha}"));
        m.inc_r(REG_D);
        m.rotulo(&format!("faixa_copia_proxima_linha{linha}"));
    }
    m.rotulo("faixa_copia_attrs_teste");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.bit_r(3, REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_copia_pronta");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("faixa_copia_attrs");
    // So a linha suja copia atributos para o cache (etapa 11): a
    // limpa ja tem os atributos iguais no cache (comparados
    // quando a mascara a incluiu; atributo novo marca todas).
    m.ld_a_mem(FAIXA_COMPARA_MASCARA);
    m.srl_r(REG_A);
    m.ld_mem_a(FAIXA_COMPARA_MASCARA);
    m.jp_cond_rotulo(COND_NC, "faixa_copia_attrs_proxima");
    m.call_rotulo("faixa_fonte_atributos");
    m.ld_de_imm(FAIXA_CACHE + 96);
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..3 {
        m.sla_r(REG_B); // B = linha*8
    }
    m.ld_r_r(REG_A, REG_E);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_E, REG_A);
    m.jp_cond_rotulo(COND_NC, "faixa_copia_attrs_de");
    m.inc_r(REG_D);
    m.rotulo("faixa_copia_attrs_de");
    m.ld_r_imm(REG_B, 8);
    m.call_rotulo("faixa_copia");
    m.rotulo("faixa_copia_attrs_proxima");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_copia_attrs");
    m.rotulo("faixa_copia_pronta");
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_a_mem(FAIXA_LINHA);
    m.ld_mem_a(FAIXA_CACHE + 120);
    m.ld_a_mem(FAIXA_FISICA);
    m.ld_mem_a(FAIXA_CACHE + 121);
    m.ld_a_mem(FAIXA_PADRAO);
    m.ld_mem_a(FAIXA_CACHE + 122);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.jp_rotulo("refluxo_construir");
    }
    if config.apresentacao != ModoApresentacaoRuntime::Refluxo {
    // Layout 28->20 (etapa 5): recalcula quando invalido
    // (ativacao/retrava ou conteudo novo em coluna descartada).
    m.ld_a_mem(FAIXA_LAYOUT_VALIDO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_pronto");
    m.call_rotulo("faixa_layout");
    m.rotulo("faixa_layout_pronto");
    // Mapa da Window: tiles de destino 0-19, 20-39 e 40-59
    // ($9000 com sinal, nos dois sabores). Reescreve quando o
    // bit4 do pendente pede (retrava/troca de sabor); o GDMA
    // do mapa vai junto dos atributos (bit3).
    m.ld_a_mem(FAIXA_PENDENTE);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_mapa_pronto");
    m.or_imm(0x18);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.ld_hl_imm(HUD_BUFFER);
    for linha in 0..3u8 {
        m.ld_r_imm(REG_A, linha * 20);
        m.ld_r_imm(REG_B, 20);
        let rotulo = format!("faixa_mapa_linha{linha}");
        m.rotulo(&rotulo);
        m.ld_hl_mais_a();
        m.inc_r(REG_A);
        m.dec_r(REG_B);
        m.jp_cond_rotulo(COND_NZ, &rotulo);
        m.ld_r_r(REG_A, REG_L);
        m.add_a_imm(12);
        m.ld_r_r(REG_L, REG_A);
        m.jp_cond_rotulo(COND_NC, &format!("faixa_mapa_sem_carry{linha}"));
        m.inc_r(REG_H);
        m.rotulo(&format!("faixa_mapa_sem_carry{linha}"));
    }
    m.rotulo("faixa_mapa_pronto");
    // Atributos de destino: paleta do quadrante da coluna fonte do
    // centro de cada tile de destino; banco VRAM 0 (tiles em $9000).
    // So recalcula quando atributo/assinatura/mapa mudaram (bit3);
    // digito do placar nao paga os 60 tiles de atributo.
    m.ld_a_mem(FAIXA_PENDENTE);
    m.bit_r(3, REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_render_prepara");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("faixa_atributos_linha");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.rotulo("faixa_atributos_tile");
    // Coluna fonte do centro do tile de destino: no layout 28,
    // a coluna mantida sob o centro (FAIXA_ATRIBUTO_COLUNA, banco
    // 4); no 32, a tabela antiga. O centro e a maioria de colunas
    // do tile de destino (span 11,2/12,8 px < quadrante de 16).
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_a_mem(FAIXA_MODO28);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_atributo_coluna32");
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_hl_imm(FAIXA_ATRIBUTO_COLUNA);
    m.jp_rotulo("faixa_atributo_coluna_pronta");
    m.rotulo("faixa_atributo_coluna32");
    m.ld_hl_rotulo("faixa_coluna_centro");
    m.rotulo("faixa_atributo_coluna_pronta");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_mem_a(VIDEO_TEMP); // coluna fonte
    // Byte de atributo no cache: +96 + linha*8 + coluna/4.
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(VIDEO_LINHA);
    for _ in 0..3 {
        m.add_a_r(REG_A);
    }
    m.add_a_r(REG_E);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_CACHE + 96);
    m.add_hl_de();
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_B, REG_A);
    // Deslocamento do quadrante: ((linha_fonte & 2) << 1) | (coluna & 2).
    m.ld_a_mem(FAIXA_LINHA);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_r(REG_C);
    m.and_imm(0x02);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(VIDEO_TEMP);
    m.and_imm(0x02);
    m.or_r(REG_C);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.rotulo("faixa_atributos_desloca");
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.jp_cond_rotulo(COND_Z, "faixa_atributos_pronto");
    m.srl_r(REG_A);
    m.dec_r(REG_C);
    m.jp_rotulo("faixa_atributos_desloca");
    m.rotulo("faixa_atributos_pronto");
    m.and_imm(0x03);
    m.ld_r_r(REG_B, REG_A);
    // Linha de respiro (2 no HUD, 0 no logo): atributo e a
    // paleta opaca do respiro, nao a do quadrante fonte.
    m.ld_a_mem(FAIXA_RESPIRO_PALETA);
    m.cp_imm(0xff);
    m.jp_cond_rotulo(COND_Z, "faixa_atributos_destino");
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.hud_linha);
    m.jp_cond_rotulo(COND_Z, "faixa_atributos_respiro_hud");
    m.xor_r(REG_A); // logo: respiro e a linha 0
    m.jp_rotulo("faixa_atributos_respiro_compara");
    m.rotulo("faixa_atributos_respiro_hud");
    m.ld_r_imm(REG_A, 2);
    m.rotulo("faixa_atributos_respiro_compara");
    m.push_bc();
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_LINHA);
    m.cp_r(REG_B);
    m.pop_bc();
    m.jp_cond_rotulo(COND_NZ, "faixa_atributos_destino");
    m.ld_r_r(REG_B, REG_C);
    m.rotulo("faixa_atributos_destino");
    // Destino no rascunho: linha*20 + coluna.
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_C, REG_A);
    for _ in 0..2 {
        m.add_a_r(REG_A);
    }
    m.add_a_r(REG_C);
    for _ in 0..2 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.add_a_r(REG_C);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_B);
    m.or_imm(0x80); // BG sobre sprite em toda a faixa (etapa 5)
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(20);
    m.jp_cond_rotulo(COND_NZ, "faixa_atributos_tile");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_atributos_linha");
    // Rascunho -> HUD_ATRIBUTOS (banco 3, stride de 32).
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    m.ld_hl_imm(HUD_ATRIBUTOS);
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    for linha in 0..3u8 {
        m.ld_r_imm(REG_B, 20);
        let rotulo = format!("faixa_atributos_copia{linha}");
        m.rotulo(&rotulo);
        m.ld_a_de();
        m.inc_de();
        m.ld_hl_mais_a();
        m.dec_r(REG_B);
        m.jp_cond_rotulo(COND_NZ, &rotulo);
        m.ld_r_r(REG_A, REG_L);
        m.add_a_imm(12);
        m.ld_r_r(REG_L, REG_A);
        m.jp_cond_rotulo(COND_NC, &format!("faixa_atributos_sem_carry{linha}"));
        m.inc_r(REG_H);
        m.rotulo(&format!("faixa_atributos_sem_carry{linha}"));
    }
    m.rotulo("faixa_render_prepara");
    // Mascara de grupos renderizados desta chamada (etapa 11):
    // zerada aqui, o render28 marca cada cache-miss e o opaco
    // so itera os grupos marcados (render32 forca linha toda).
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    for i in 0..3u16 {
        m.ld_mem_a(FAIXA_GRUPOS_RENDERIZADOS + i);
    }
    m.ld_a_mem(FAIXA_MODO28);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_render28");
    // Renderiza os tiles comprimidos a partir da CHR ROM.
    m.ld_r_imm(REG_A, config.banco_chr);
    m.ld_mem_a(0x2000);
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.ld_hl_imm(FAIXA_TILES);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa_render_linha");
    // Linha limpa no cache: pula a renderizacao (320 bytes).
    // B = bit da linha em FAIXA_LINHA_SUJA (1, 2 ou 4).
    m.ld_r_imm(REG_B, 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_render_testar");
    m.rotulo("faixa_render_bit");
    m.sla_r(REG_B);
    m.dec_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_render_bit");
    m.rotulo("faixa_render_testar");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.and_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_render_faz");
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(64);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa_render_pulo1");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa_render_pulo1");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_render_linha");
    m.jp_rotulo("faixa_render_fim");
    m.rotulo("faixa_render_faz");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA); // grupo de 8 tiles fonte -> 5 destino
    m.rotulo("faixa_render_grupo");
    // Coleta os 8 indices de tile do grupo (cache, banco 4) em
    // sequencia: HL = FAIXA_CACHE + linha*32 + grupo*8.
    m.ld_a_mem(VIDEO_LINHA);
    for _ in 0..5 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    for _ in 0..3 {
        m.add_a_r(REG_A);
    }
    m.add_a_r(REG_E);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_CACHE);
    m.add_hl_de();
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    for _ in 0..8 {
        m.ld_a_hl_mais();
        m.ld_de_a();
        m.inc_de();
    }
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP); // linha de pixel 0-7
    m.rotulo("faixa_render_pixel");
    // Pedacos comprimidos de 5 bits por plano.
    for i in 0..8u16 {
        // Endereco CHR: $4000 + padrao*$1000 + tile*16 + pixel.
        m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + i);
        m.ld_r_r(REG_B, REG_A);
        for _ in 0..4 {
            m.add_a_r(REG_A);
        }
        m.ld_r_r(REG_C, REG_A);
        m.ld_a_mem(VIDEO_TEMP);
        m.or_r(REG_C);
        m.ld_r_r(REG_L, REG_A);
        m.ld_r_r(REG_A, REG_B);
        for _ in 0..4 {
            m.srl_r(REG_A);
        }
        m.add_a_imm(0x40);
        m.ld_r_r(REG_C, REG_A);
        m.ld_a_mem(FAIXA_PADRAO);
        m.add_a_r(REG_C);
        m.ld_r_r(REG_H, REG_A);
        // Plano 0.
        m.ld_r_r(REG_A, REG_HL);
        m.ld_r_r(REG_E, REG_A);
        m.ld_r_imm_alto_rotulo(REG_D, "compressao_5bits");
        m.ld_a_de();
        m.ld_mem_a(FAIXA_RASCUNHO + i);
        // Plano 1 (byte +8 no tile do NES).
        m.ld_r_r(REG_A, REG_L);
        m.add_a_imm(8);
        m.ld_r_r(REG_L, REG_A);
        m.ld_r_r(REG_A, REG_HL);
        m.ld_r_r(REG_E, REG_A);
        m.ld_r_imm_alto_rotulo(REG_D, "compressao_5bits");
        m.ld_a_de();
        m.ld_mem_a(FAIXA_RASCUNHO + 8 + i);
    }
    // Combina 8 pedacos de 5 bits em 5 bytes, por plano:
    // D0=c0<<3|c1>>2, D1=c1<<6|c2<<1|c3>>4, D2=c3<<4|c4>>1,
    // D3=c4<<7|c5<<2|c6>>3, D4=c6<<5|c7.
    m.ld_a_mem(VIDEO_DESTINO);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.ld_r_r(REG_D, REG_A);
    for destino in 0..5u16 {
        for plano in 0..2u16 {
            let c = |i: u16| FAIXA_RASCUNHO + plano * 8 + i;
            let (a, desloca_a, b, desloca_b): (u16, i32, Option<u16>, i32) =
                match destino {
                    0 => (c(0), 3, Some(c(1)), -2),
                    1 => (c(1), 6, Some(c(2)), 1),
                    2 => (c(3), 4, Some(c(4)), -1),
                    3 => (c(4), 7, Some(c(5)), 2),
                    _ => (c(6), 5, Some(c(7)), 0),
                };
            m.ld_a_mem(a);
            for _ in 0..desloca_a {
                m.add_a_r(REG_A);
            }
            m.ld_r_r(REG_B, REG_A);
            if let Some(b) = b {
                m.ld_a_mem(b);
                if desloca_b > 0 {
                    for _ in 0..desloca_b {
                        m.add_a_r(REG_A);
                    }
                } else {
                    for _ in 0..-desloca_b {
                        m.srl_r(REG_A);
                    }
                }
                m.or_r(REG_B);
            }
            if destino == 1 {
                // D1 ainda recebe c3>>4.
                m.ld_r_r(REG_B, REG_A);
                m.ld_a_mem(c(3));
                for _ in 0..4 {
                    m.srl_r(REG_A);
                }
                m.or_r(REG_B);
            }
            if destino == 3 {
                // D3 ainda recebe c6>>3.
                m.ld_r_r(REG_B, REG_A);
                m.ld_a_mem(c(6));
                for _ in 0..3 {
                    m.srl_r(REG_A);
                }
                m.or_r(REG_B);
            }
            m.ld_de_a();
            m.inc_de();
        }
        if destino < 4 {
            // Proximo tile de destino: +16, ja andamos 2.
            m.ld_r_r(REG_A, REG_E);
            m.add_a_imm(14);
            m.ld_r_r(REG_E, REG_A);
            m.jp_cond_rotulo(
                COND_NC,
                &format!("faixa_render_sem_carry{destino}"),
            );
            m.inc_r(REG_D);
            m.rotulo(&format!("faixa_render_sem_carry{destino}"));
        }
    }
    // Proxima linha de pixel: destino base +2.
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(2);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa_render_destino_ok");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa_render_destino_ok");
    m.ld_a_mem(VIDEO_TEMP);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_NZ, "faixa_render_pixel");
    // Proximo grupo: base ja andou 16 (8 linhas x 2), faltam 64
    // para os 80 bytes dos 5 tiles do grupo.
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(64);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa_render_grupo_ok");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa_render_grupo_ok");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "faixa_render_grupo");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_render_linha");
    m.rotulo("faixa_render_fim");
    m.call_rotulo("faixa_opaco_geral");
    // Linhas renderizadas aguardam GDMA (so elas, 320 bytes cada).
    m.ld_a_mem(FAIXA_PENDENTE);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.or_r(REG_B);
    m.ld_mem_a(FAIXA_PENDENTE);
    // Restaura banco de codigo e WRAM e fecha o handshake. O
    // bit5 da apresentacao e derivado no aplicar_video.
    m.ld_a_mem(BANCO_CODIGO);
    m.ld_mem_a(0x2000);
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_PREPARANDO);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();

    // faixa_opaco_geral (etapa 5): nas 3 linhas renderizadas,
    // tile cujo atributo usa paleta com cor 1 == cor de fundo tem
    // os pixels transparentes (valor 0) virados para valor 1
    // (plano0 |= ~plano1): mesma cor na tela, mas opaco contra
    // sprite. Generaliza o respiro opaco anterior (so a linha de
    // respiro, so com a paleta achada). Entrada/saida com o banco
    // WRAM da faixa selecionado.
    //
    // Etapa 11: so os grupos renderizados nesta chamada
    // (cache-miss, FAIXA_GRUPOS_RENDERIZADOS) passam pelo opaco;
    // grupo com cache-hit ja esta opaco da renderizacao dele e
    // paleta/atributo nao mudaram desde entao. Linha forcada em
    // FAIXA_OPACO_FORCA (paleta/atributo/assinatura/layout/
    // retrava/lote/ctrl/boot) ou render32 (sem cache de grupo)
    // refaz a linha toda, como antes. A forca da linha limpa ao
    // fim da linha suja; linha nao suja mantem a forca pendente.
    // VIDEO_TEMP2 guarda a mascara de grupos da linha e
    // VIDEO_TEMP o grupo corrente; FAIXA_SUJO conta os 5 tiles.
    m.rotulo("faixa_opaco_geral");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("faixa_opaco_linha");
    // Linha suja? B = bit da linha.
    m.ld_r_imm(REG_B, 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_opaco_testar");
    m.rotulo("faixa_opaco_bit");
    m.sla_r(REG_B);
    m.dec_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_bit");
    m.rotulo("faixa_opaco_testar");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.and_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "faixa_opaco_proxima");
    // Mascara de grupos: forcada ou render32 = os 4 grupos.
    m.ld_a_mem(FAIXA_MODO28);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_opaco_todos_grupos");
    m.ld_a_mem(FAIXA_OPACO_FORCA);
    m.and_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_todos_grupos");
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_GRUPOS_RENDERIZADOS);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.jp_rotulo("faixa_opaco_mascara_pronta");
    m.rotulo("faixa_opaco_todos_grupos");
    m.ld_r_imm(REG_A, 0x0f);
    m.rotulo("faixa_opaco_mascara_pronta");
    m.ld_mem_a(VIDEO_TEMP2);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_opaco_limpa_forca");
    // Atributos da linha (banco 3) -> rascunho.
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    m.ld_a_mem(VIDEO_LINHA);
    for _ in 0..5 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(HUD_ATRIBUTOS);
    m.add_hl_de();
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.ld_r_imm(REG_B, 20);
    m.rotulo("faixa_opaco_copia_attr");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_copia_attr");
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP); // grupo 0-3
    m.rotulo("faixa_opaco_grupo");
    // Grupo marcado? A mascara anda um bit por grupo.
    m.ld_a_mem(VIDEO_TEMP2);
    m.srl_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP2);
    m.jp_cond_rotulo(COND_NC, "faixa_opaco_proximo_grupo");
    // Coluna inicial do grupo (grupo*5) e 5 tiles por grupo.
    m.ld_a_mem(VIDEO_TEMP);
    m.ld_r_r(REG_B, REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_B);
    m.ld_mem_a(VIDEO_COLUNA);
    m.ld_r_imm(REG_A, 5);
    m.ld_mem_a(FAIXA_SUJO);
    m.rotulo("faixa_opaco_tile");
    // Paleta do tile: cor 1 == cor de fundo?
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.and_imm(0x03);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.inc_r(REG_A); // paleta*4+1
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(PALETA);
    m.add_hl_de();
    m.ld_a_mem(PALETA);
    m.cp_r(REG_HL);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_proximo_tile");
    // HL = FAIXA_TILES + linha*320 + coluna*16.
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    for _ in 0..6 {
        m.sla_r(REG_E);
        m.rl_r(REG_D);
    } // DE = linha*64
    m.ld_hl_imm(FAIXA_TILES);
    m.add_hl_de();
    m.add_hl_de();
    m.add_hl_de();
    m.add_hl_de();
    m.add_hl_de(); // + linha*320
    m.ld_a_mem(VIDEO_COLUNA);
    for _ in 0..4 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.add_hl_de();
    m.ld_r_imm(REG_B, 8);
    m.rotulo("faixa_opaco_byte");
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL); // plano1
    m.cpl();
    m.dec_hl();
    m.or_r(REG_HL); // plano0 |= ~plano1
    m.ld_r_r(REG_HL, REG_A);
    m.inc_hl();
    m.inc_hl();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_byte");
    m.rotulo("faixa_opaco_proximo_tile");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.ld_a_mem(FAIXA_SUJO);
    m.dec_r(REG_A);
    m.ld_mem_a(FAIXA_SUJO);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_tile");
    m.rotulo("faixa_opaco_proximo_grupo");
    m.ld_a_mem(VIDEO_TEMP);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_grupo");
    m.rotulo("faixa_opaco_limpa_forca");
    // Linha suja processada: a forca dela foi atendida (linha
    // toda, ou grupos renderizados com paleta/atributo estaveis
    // desde a ultima forca). B = bit da linha, recalculado.
    m.ld_r_imm(REG_B, 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_opaco_limpa_testar");
    m.rotulo("faixa_opaco_limpa_bit");
    m.sla_r(REG_B);
    m.dec_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_limpa_bit");
    m.rotulo("faixa_opaco_limpa_testar");
    m.ld_r_r(REG_A, REG_B);
    m.cpl();
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_OPACO_FORCA);
    m.and_r(REG_B);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.rotulo("faixa_opaco_proxima");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_opaco_linha");
    m.ret();

    // faixa_layout (etapa 5): escolhe ate 4 colunas de tile vazias
    // nas 3 linhas para descartar (224->160 em vez de 256->160).
    // Vazia = tile com os 16 bytes da CHR zerados nas 3 linhas.
    // Escolha: a vazia mais perto de cada quarto (4, 12, 20, 28),
    // para nao concentrar o corte num campo so. Sem 4 vazias,
    // MODO28=0 e a compressao antiga continua. Entrada/saida com
    // banco WRAM da faixa; restaura o banco de codigo.
    m.rotulo("faixa_layout");
    for i in 0..4u16 {
        m.ld_r_imm(REG_A, 0xff);
        m.ld_mem_a(FAIXA_DESCARTADAS + i); // candidatas vazias
    }
    m.ld_r_imm(REG_A, config.banco_chr);
    m.ld_mem_a(0x2000);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("faixa_layout_linha");
    // Tiles da linha do cache (banco 4) -> rascunho.
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_a_mem(VIDEO_LINHA);
    for _ in 0..5 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_CACHE);
    m.add_hl_de();
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.ld_r_imm(REG_B, 32);
    m.rotulo("faixa_layout_copia");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_copia");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.rotulo("faixa_layout_tile");
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL); // tile
    m.rotulo("faixa_layout_or");
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..3 { m.srl_r(REG_A); }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_rotulo("faixa_tiles_vazios");
    m.add_hl_de();
    m.ld_a_mem(FAIXA_PADRAO);
    m.or_r(REG_A);
    m.jr_cond_rotulo(COND_Z, "faixa_layout_vazio_padrao");
    m.ld_de_imm(32);
    m.add_hl_de();
    m.rotulo("faixa_layout_vazio_padrao");
    m.ld_r_r(REG_A, REG_B);
    m.and_imm(0x07);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.push_hl();
    m.ld_hl_rotulo("mascara_bit");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.pop_hl();
    m.and_r(REG_HL);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_proximo"); // vazio: candidata fica
    // Tem tinta: limpa o bit da coluna nas candidatas.
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_C, REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_DESCARTADAS);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x07);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("faixa_layout_mascara");
    m.ld_r_r(REG_E, REG_C);
    m.ld_r_imm(REG_D, 0);
    m.push_hl();
    m.ld_hl_rotulo("mascara_bit");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.pop_hl();
    m.rotulo("faixa_layout_mascara_pronta");
    m.cpl();
    m.and_r(REG_HL);
    m.ld_r_r(REG_HL, REG_A);
    m.rotulo("faixa_layout_proximo");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(32);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_tile");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_linha");
    // Conta candidatas.
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP); // quantidade
    m.ld_mem_a(VIDEO_COLUNA);
    m.rotulo("faixa_layout_conta");
    m.call_rotulo("faixa_layout_bit"); // A=1 se coluna vazia
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_layout_conta_proxima");
    m.ld_a_mem(VIDEO_TEMP);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP);
    m.rotulo("faixa_layout_conta_proxima");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(32);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_conta");
    m.ld_a_mem(VIDEO_TEMP);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NC, "faixa_layout_escolhe");
    // Sem 4 vazias: compressao antiga.
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_MODO28);
    for i in 0..4u16 {
        m.ld_mem_a(FAIXA_DESCARTADAS + i);
    }
    m.jp_rotulo("faixa_layout_fim");
    m.rotulo("faixa_layout_escolhe");
    // Escolhidas em rascunho+40..43, inicializadas em $FF.
    m.ld_r_imm(REG_A, 0xff);
    for i in 0..4u16 {
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 40 + i);
    }
    for (indice, centro) in [(0u16, 4u8), (1, 12), (2, 20), (3, 28)] {
        // Melhor coluna vazia nao escolhida perto do centro.
        m.ld_r_imm(REG_A, 0xff);
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 44); // melhor coluna
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 45); // melhor distancia
        m.xor_r(REG_A);
        m.ld_mem_a(VIDEO_COLUNA);
        m.rotulo(&format!("faixa_layout_varre{indice}"));
        m.call_rotulo("faixa_layout_bit");
        m.or_r(REG_A);
        m.jp_cond_rotulo(COND_Z, &format!("faixa_layout_varre_proxima{indice}"));
        // Ja escolhida?
        for j in 0..4u16 {
            m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + 40 + j);
            m.ld_r_r(REG_B, REG_A);
            m.ld_a_mem(VIDEO_COLUNA);
            m.cp_r(REG_B);
            m.jp_cond_rotulo(COND_Z, &format!("faixa_layout_varre_proxima{indice}"));
        }
        // Distancia |coluna - centro|.
        m.ld_a_mem(VIDEO_COLUNA);
        m.cp_imm(centro);
        m.jp_cond_rotulo(COND_NC, &format!("faixa_layout_dist{indice}"));
        m.ld_r_imm(REG_A, centro);
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(VIDEO_COLUNA);
        m.ld_r_r(REG_C, REG_A);
        m.ld_r_r(REG_A, REG_B);
        m.sub_r(REG_C);
        m.jp_rotulo(&format!("faixa_layout_dist_pronta{indice}"));
        m.rotulo(&format!("faixa_layout_dist{indice}"));
        m.sub_imm(centro);
        m.rotulo(&format!("faixa_layout_dist_pronta{indice}"));
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + 45);
        m.cp_r(REG_B);
        m.jp_cond_rotulo(COND_C, &format!("faixa_layout_varre_proxima{indice}"));
        m.jp_cond_rotulo(COND_Z, &format!("faixa_layout_varre_proxima{indice}"));
        m.ld_r_r(REG_A, REG_B);
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 45);
        m.ld_a_mem(VIDEO_COLUNA);
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 44);
        m.rotulo(&format!("faixa_layout_varre_proxima{indice}"));
        m.ld_a_mem(VIDEO_COLUNA);
        m.inc_r(REG_A);
        m.ld_mem_a(VIDEO_COLUNA);
        m.cp_imm(32);
        m.jp_cond_rotulo(COND_NZ, &format!("faixa_layout_varre{indice}"));
        m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + 44);
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 40 + indice);
    }
    // Bitmap final das descartadas.
    for i in 0..4u16 {
        m.xor_r(REG_A);
        m.ld_mem_a(FAIXA_DESCARTADAS + i);
    }
    for j in 0..4u16 {
        m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + 40 + j);
        m.ld_mem_a(VIDEO_COLUNA);
        m.ld_r_r(REG_C, REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.srl_r(REG_A);
        m.ld_r_r(REG_E, REG_A);
        m.ld_r_imm(REG_D, 0);
        m.ld_hl_imm(FAIXA_DESCARTADAS);
        m.add_hl_de();
        m.ld_r_r(REG_A, REG_C);
        m.and_imm(0x07);
        m.ld_r_r(REG_C, REG_A);
        m.ld_r_r(REG_E, REG_C);
        m.ld_r_imm(REG_D, 0);
        m.push_hl();
        m.ld_hl_rotulo("mascara_bit");
        m.add_hl_de();
        m.ld_r_r(REG_A, REG_HL);
        m.pop_hl();
        m.or_r(REG_HL);
        m.ld_r_r(REG_HL, REG_A);
    }
    // Colunas mantidas em ordem (banco 4) e coluna do atributo.
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.ld_mem_a(VIDEO_TEMP); // indice mantida
    m.rotulo("faixa_layout_mantidas");
    m.call_rotulo("faixa_layout_bit"); // A=1 se descartada
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_mantidas_proxima");
    m.ld_a_mem(VIDEO_TEMP);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_COLUNAS);
    m.add_hl_de();
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(VIDEO_TEMP);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP);
    m.rotulo("faixa_layout_mantidas_proxima");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(32);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_mantidas");
    // Atributo: coluna mantida sob o centro de cada destino.
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.rotulo("faixa_layout_atributo");
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_rotulo("faixa_atributo_indice28");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL); // indice na lista mantida
    m.ld_r_r(REG_E, REG_A);
    m.ld_hl_imm(FAIXA_COLUNAS);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL); // coluna fonte
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_hl_imm(FAIXA_ATRIBUTO_COLUNA);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_B);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(20);
    m.jp_cond_rotulo(COND_NZ, "faixa_layout_atributo");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_MODO28);
    // Layout novo: re-renderiza tudo e recalcula atributos.
    m.ld_r_imm(REG_A, 7);
    m.ld_mem_a(FAIXA_LINHA_SUJA);
    m.ld_mem_a(FAIXA_OPACO_FORCA);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x0f);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.rotulo("faixa_layout_fim");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_LAYOUT_VALIDO);
    m.ld_a_mem(BANCO_CODIGO);
    m.ld_mem_a(0x2000);
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ret();

    // faixa_layout_bit: A=1 se o bit VIDEO_COLUNA esta setado em
    // FAIXA_DESCARTADAS (candidatas vazias ou descartadas finais).
    m.rotulo("faixa_layout_bit");
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_C, REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_DESCARTADAS);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x07);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.push_hl();
    m.ld_hl_rotulo("mascara_bit");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.pop_hl();
    m.rotulo("faixa_layout_bit_desloca");
    m.and_r(REG_HL);
    m.ret_cond(COND_Z);
    m.ld_r_imm(REG_A, 1);
    m.ret();

    // Indice na lista mantida sob o centro de cada tile destino
    // (centro px destino*8+4, fonte centro*7/5, tile fonte/8).
    m.rotulo("faixa_atributo_indice28");
    for destino in 0..20usize {
        let fonte_px = (destino * 8 + 4) * 7 / 5;
        m.byte((fonte_px / 8) as u8);
    }

    // faixa_render28: como faixa_render, mas grupos de 7 tiles
    // mantidos -> 5 destino (224->160). Pedacos pelas tabelas
    // compressao_28_tile{t}; combinacao gerada por destino.
    m.rotulo("faixa_render28");
    m.ld_r_imm(REG_A, config.banco_chr);
    m.ld_mem_a(0x2000);
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.ld_hl_imm(FAIXA_TILES);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa28_linha");
    m.ld_r_imm(REG_B, 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa28_testar");
    m.rotulo("faixa28_bit");
    m.sla_r(REG_B);
    m.dec_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa28_bit");
    m.rotulo("faixa28_testar");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.and_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa28_faz");
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(64);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa28_pulo1");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa28_pulo1");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa28_linha");
    m.jp_rotulo("faixa_render_fim");
    m.rotulo("faixa28_faz");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA); // grupo 0-3
    m.rotulo("faixa28_grupo");
    // Coleta os 7 tiles mantidos do grupo e pre-computa a base CHR
    // de cada um (etapa 7: antes grupo*7, linha*32 e o endereco
    // CHR eram recalculados por tile e por linha de pixel).
    // HL = FAIXA_COLUNAS + grupo*7, DE = FAIXA_CACHE + linha*32.
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..3 {
        m.add_a_r(REG_A);
    }
    m.sub_r(REG_B); // grupo*7
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_COLUNAS);
    m.add_hl_de();
    m.push_hl();
    m.ld_a_mem(VIDEO_LINHA);
    for _ in 0..5 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_CACHE);
    m.add_hl_de();
    m.ld_r_r(REG_E, REG_L);
    m.ld_r_r(REG_D, REG_H);
    m.pop_hl();
    for t in 0..7u16 {
        m.ld_a_hl_mais(); // coluna fonte
        m.push_hl();
        m.push_de();
        m.ld_r_r(REG_L, REG_A);
        m.ld_r_imm(REG_H, 0);
        m.add_hl_de();
        m.ld_r_r(REG_A, REG_HL); // tile
        m.pop_de();
        m.pop_hl();
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + t);
        // Base CHR: $4000 + padrao*$1000 + tile*16, em
        // FAIXA_ATRIBUTOS_RASCUNHO+16+2*t (lo, hi).
        m.ld_r_r(REG_B, REG_A);
        for _ in 0..4 {
            m.add_a_r(REG_A);
        }
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 16 + 2 * t);
        m.ld_r_r(REG_A, REG_B);
        for _ in 0..4 {
            m.srl_r(REG_A);
        }
        m.add_a_imm(0x40);
        m.ld_r_r(REG_B, REG_A);
        m.ld_a_mem(FAIXA_PADRAO);
        m.add_a_r(REG_B);
        m.ld_mem_a(FAIXA_ATRIBUTOS_RASCUNHO + 17 + 2 * t);
    }
    // Cache de grupo (etapa 10): se os 7 tiles fonte e o padrao
    // CHR sao os mesmos da ultima renderizacao deste grupo, os
    // 80 bytes de destino ja estao em FAIXA_TILES; pula o render
    // inteiro do grupo. A linha continua pendente para o GDMA
    // (transferencia barata), so o render de CPU some. O opaco
    // roda depois sobre a linha e e idempotente.
    // HL = FAIXA_GRUPO_CACHE + (linha*4 + grupo)*8 (banco 4 ativo).
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.add_a_r(REG_B);
    for _ in 0..3 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_GRUPO_CACHE);
    m.add_hl_de();
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.ld_r_imm(REG_B, 7);
    m.rotulo("faixa28_cache_compara");
    m.ld_a_de();
    m.inc_de();
    m.cp_r(REG_HL);
    m.inc_hl();
    m.jp_cond_rotulo(COND_NZ, "faixa28_cache_falhou");
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa28_cache_compara");
    m.ld_a_mem(FAIXA_PADRAO);
    m.cp_r(REG_HL);
    m.jp_cond_rotulo(COND_NZ, "faixa28_cache_falhou");
    // Acerto: destino avanca os 80 bytes do grupo e vai ao proximo.
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(80);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa28_cache_pula_ok");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa28_cache_pula_ok");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "faixa28_grupo");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa28_linha");
    m.jp_rotulo("faixa_render_fim");
    m.rotulo("faixa28_cache_falhou");
    // Marca o grupo como renderizado nesta chamada para o
    // opaco (etapa 11); B/DE/HL sao recalculados logo abaixo.
    m.ld_r_imm(REG_B, 1);
    m.ld_a_mem(VIDEO_COLUNA); // grupo 0-3
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa28_marca_testar");
    m.rotulo("faixa28_marca_bit");
    m.sla_r(REG_B);
    m.dec_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa28_marca_bit");
    m.rotulo("faixa28_marca_testar");
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_GRUPOS_RENDERIZADOS);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.or_r(REG_B);
    m.ld_r_r(REG_HL, REG_A);
    // Falha: grava tiles+padrao no cache do grupo e renderiza.
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.add_a_r(REG_B);
    for _ in 0..3 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_GRUPO_CACHE);
    m.add_hl_de();
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.ld_r_imm(REG_B, 7);
    m.rotulo("faixa28_cache_grava");
    m.ld_a_de();
    m.inc_de();
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa28_cache_grava");
    m.ld_a_mem(FAIXA_PADRAO);
    m.ld_r_r(REG_HL, REG_A);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP); // linha de pixel
    m.rotulo("faixa28_pixel");
    // Linha de pixel em C (etapa 11): a coleta dos 7 tiles nao
    // relê VIDEO_TEMP nem usa B como rascunho a cada tile.
    m.ld_a_mem(VIDEO_TEMP);
    m.ld_r_r(REG_C, REG_A);
    for t in 0..7u16 {
        m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + 16 + 2 * t);
        m.or_r(REG_C);
        m.ld_r_r(REG_L, REG_A);
        m.ld_a_mem(FAIXA_ATRIBUTOS_RASCUNHO + 17 + 2 * t);
        m.ld_r_r(REG_H, REG_A);
        m.ld_r_r(REG_A, REG_HL);
        m.ld_r_r(REG_E, REG_A);
        m.ld_r_imm_alto_rotulo(REG_D, &format!("compressao_28_tile{t}"));
        m.ld_a_de();
        m.ld_mem_a(FAIXA_RASCUNHO + t);
        m.ld_r_r(REG_A, REG_L);
        m.add_a_imm(8);
        m.ld_r_r(REG_L, REG_A);
        m.ld_r_r(REG_A, REG_HL);
        m.ld_r_r(REG_E, REG_A);
        m.ld_r_imm_alto_rotulo(REG_D, &format!("compressao_28_tile{t}"));
        m.ld_a_de();
        m.ld_mem_a(FAIXA_RASCUNHO + 8 + t);
    }
    // Combina pedacos em 5 bytes por plano. Pedaco t: bits
    // amostrados alinhados a esquerda; destino dx de cada bit e
    // conhecido em tempo de geracao.
    m.ld_a_mem(VIDEO_DESTINO);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.ld_r_r(REG_D, REG_A);
    // dx de cada bit de cada pedaco: (t, i) -> dx
    let mut bits_pedaco: Vec<Vec<usize>> = vec![Vec::new(); 7];
    for dx in 0..40usize {
        let fonte = (dx * 7 + 3) / 5;
        bits_pedaco[fonte / 8].push(dx);
    }
    for destino in 0..5usize {
        for plano in 0..2u16 {
            let mut primeiro = true;
            for t in 0..7usize {
                // Agrupa bits do pedaco neste destino por
                // deslocamento: uma contribuicao mascarada por
                // grupo (sem vazar bit de outro destino).
                let mut grupos: Vec<(i32, u8)> = Vec::new();
                for (i, dx) in bits_pedaco[t].iter().enumerate() {
                    if dx / 8 != destino {
                        continue;
                    }
                    let desloca = (dx % 8) as i32 - i as i32;
                    let mascara = 1u8 << (7 - (dx % 8));
                    if let Some(g) = grupos.iter_mut().find(|g| g.0 == desloca) {
                        g.1 |= mascara;
                    } else {
                        grupos.push((desloca, mascara));
                    }
                }
                for (desloca, mascara) in grupos {
                    m.ld_a_mem(FAIXA_RASCUNHO + plano * 8 + t as u16);
                    if desloca > 0 {
                        for _ in 0..desloca {
                            m.srl_r(REG_A);
                        }
                    } else {
                        for _ in 0..-desloca {
                            m.add_a_r(REG_A);
                        }
                    }
                    m.and_imm(mascara);
                    if primeiro {
                        m.ld_r_r(REG_B, REG_A);
                        primeiro = false;
                    } else {
                        m.or_r(REG_B);
                        m.ld_r_r(REG_B, REG_A);
                    }
                }
            }
            m.ld_r_r(REG_A, REG_B);
            m.ld_de_a();
            m.inc_de();
        }
        if destino < 4 {
            m.ld_r_r(REG_A, REG_E);
            m.add_a_imm(14);
            m.ld_r_r(REG_E, REG_A);
            m.jp_cond_rotulo(COND_NC, &format!("faixa28_sem_carry{destino}"));
            m.inc_r(REG_D);
            m.rotulo(&format!("faixa28_sem_carry{destino}"));
        }
    }
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(2);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa28_destino_ok");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa28_destino_ok");
    m.ld_a_mem(VIDEO_TEMP);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_NZ, "faixa28_pixel");
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(64);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "faixa28_grupo_ok");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("faixa28_grupo_ok");
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "faixa28_grupo");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "faixa28_linha");
    m.jp_rotulo("faixa_render_fim");

    // faixa_comprimir_byte: A = byte do plano -> 5 bits (tabela).
    // Preserva BC, DE, HL.
    m.rotulo("faixa_comprimir_byte");
    m.push_hl();
    m.push_de();
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_rotulo("compressao_5bits");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.pop_de();
    m.pop_hl();
    m.ret();

    }
    // faixa_linha_fonte: A = linha fonte da VIDEO_LINHA (0-2).
    // HUD: 3,4,5. Logo: 9,10,11 (respiro + logo); Konami,
    // copyright e menu vem do BG recomposto ao redor da faixa
    // (WY=16, origem Y=4, SCY=40 abaixo da faixa).
    m.rotulo("faixa_linha_fonte");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_NZ, "faixa_linha_fonte_normal");
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_imm(config.logo_linha);
    m.ret();
    m.rotulo("faixa_linha_fonte_normal");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_r(REG_B);
    m.ret();

    // faixa_fonte_tiles: HL = sombra da linha fonte VIDEO_LINHA
    // (quem le seleciona o banco; HL so endereco).
    m.rotulo("faixa_fonte_tiles");
    m.call_rotulo("faixa_linha_fonte");
    m.push_af();
    m.ld_a_mem(FAIXA_FISICA);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.pop_af();
    m.push_af();
    for _ in 0..5 {
        m.add_a_r(REG_A);
    }
    m.ld_r_r(REG_L, REG_A);
    m.pop_af();
    m.cp_imm(8);
    m.ret_cond(COND_C);
    m.inc_r(REG_H);
    m.ret();

    // faixa_fonte_atributos: HL = linha de atributos da linha fonte
    // VIDEO_LINHA (0-2) na sombra.
    m.rotulo("faixa_fonte_atributos");
    m.ld_a_mem(FAIXA_FISICA);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.call_rotulo("faixa_linha_fonte");
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    for _ in 0..3 {
        m.add_a_r(REG_A);
    }
    m.add_a_imm(0xc0);
    m.ld_r_r(REG_L, REG_A);
    m.jp_cond_rotulo(COND_NC, "faixa_fonte_atributos_ok");
    m.inc_r(REG_H);
    m.rotulo("faixa_fonte_atributos_ok");
    m.ld_r_r(REG_A, REG_H);
    m.add_a_imm(3);
    m.ld_r_r(REG_H, REG_A);
    m.ret();

    // faixa_marca_linha_suja: bit da VIDEO_LINHA em FAIXA_LINHA_SUJA.
    m.rotulo("faixa_marca_linha_suja");
    m.ld_r_imm(REG_B, 1);
    m.ld_a_mem(VIDEO_LINHA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_marca_pronta");
    m.rotulo("faixa_marca_bit");
    m.sla_r(REG_B);
    m.dec_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "faixa_marca_bit");
    m.rotulo("faixa_marca_pronta");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.or_r(REG_B);
    m.ld_mem_a(FAIXA_LINHA_SUJA);
    m.ret();

    // faixa_compara: B bytes (<=32), HL fonte (banco 2), DE cache
    // (banco 4); marca FAIXA_SUJO se algum difere. Avanca HL e DE.
    // Em lote pelo rascunho fixo: alternar o banco WRAM a cada byte
    // custava duas escritas em FF70 por byte comparado.
    m.rotulo("faixa_compara");
    m.push_de();
    m.push_bc();
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.rotulo("faixa_compara_le");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_compara_le");
    m.pop_bc();
    m.pop_de();
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.rotulo("faixa_compara_confere");
    m.ld_a_de();
    m.inc_de();
    m.cp_r(REG_HL);
    m.inc_hl();
    m.jp_cond_rotulo(COND_Z, "faixa_compara_igual");
    m.ld_a_mem(FAIXA_SUJO);
    m.cp_imm(2);
    m.jp_cond_rotulo(COND_NZ, "faixa_compara_marca");
    // Tile mudou: se a coluna estava descartada no layout 28, o
    // layout nao vale mais (conteudo novo no vao).
    m.ld_a_mem(FAIXA_MODO28);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "faixa_compara_marca");
    m.push_bc();
    m.push_hl();
    m.ld_r_imm(REG_A, 32);
    m.sub_r(REG_B); // coluna = 32 - restantes
    m.ld_r_r(REG_C, REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(FAIXA_DESCARTADAS);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x07);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("faixa_compara_bitmap");
    m.ld_r_r(REG_E, REG_C);
    m.ld_r_imm(REG_D, 0);
    m.push_hl();
    m.ld_hl_rotulo("mascara_bit");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.pop_hl();
    m.rotulo("faixa_compara_bitmap_pronto");
    m.and_r(REG_HL);
    m.jp_cond_rotulo(COND_Z, "faixa_compara_layout_ok");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_LAYOUT_VALIDO);
    m.rotulo("faixa_compara_layout_ok");
    m.pop_hl();
    m.pop_bc();
    m.rotulo("faixa_compara_marca");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_SUJO);
    m.rotulo("faixa_compara_igual");
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_compara_confere");
    m.ret();

    // faixa_copia: B bytes (<=32), HL fonte (banco 2) -> DE cache
    // (banco 4), em lote pelo rascunho. Avanca HL e DE.
    m.rotulo("faixa_copia");
    m.push_de();
    m.push_bc();
    m.push_hl(); // fonte: HL volta avancado de B no fim
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.rotulo("faixa_copia_le");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_copia_le");
    m.pop_hl();
    m.pop_bc();
    m.pop_de();
    m.push_bc();
    m.ld_r_imm(REG_A, BANCO_WRAM_FAIXA);
    m.ldh_imm_a(0x70);
    m.push_hl();
    m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.rotulo("faixa_copia_escreve");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "faixa_copia_escreve");
    m.pop_hl();
    m.pop_bc();
    m.ld_r_r(REG_A, REG_L);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_L, REG_A);
    m.ret_cond(COND_NC);
    m.inc_r(REG_H);
    m.ret();

    // Coluna fonte do centro de cada tile de destino da faixa:
    // centro x = destino*8+4, fonte = centro*256/160/8.
    m.rotulo("faixa_coluna_centro");
    for coluna in [0u8, 2, 4, 5, 7, 8, 10, 11, 13, 14, 16, 18, 19, 21, 22, 24, 25, 27, 29, 30] {
        m.byte(coluna);
    }

    // copiar_hud_sem_chr: copia sem compressao (colunas 6-25),
    // buffers da faixa (tiles contiguos da sombra; atributos pelo
    // janela_byte com cache do par, como na janela principal).
    // So roda com HUD ativo; rolagem zero ja foi garantida.
    m.rotulo("copiar_hud_sem_chr");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    // Origem virtual para os atributos: X0/Y0 com a base do ctrl.
    m.ld_r_imm(REG_A, 6);
    m.ld_mem_a(VIDEO_X0);
    if config.espelhamento != Espelhamento::Horizontal {
        m.ld_a_mem(PPU_CTRL);
        m.bit_r(0, REG_A);
        m.jp_cond_rotulo(COND_Z, "hud_x0_pronto");
        m.ld_r_imm(REG_A, 32 + 6);
        m.ld_mem_a(VIDEO_X0);
    }
    m.rotulo("hud_x0_pronto");
    m.ld_r_imm(REG_A, config.hud_linha);
    m.ld_mem_a(VIDEO_Y0);
    if config.espelhamento != Espelhamento::Vertical {
        m.ld_a_mem(PPU_CTRL);
        m.bit_r(1, REG_A);
        m.jp_cond_rotulo(COND_Z, "hud_y0_pronto");
        m.ld_r_imm(REG_A, 30 + 3);
        m.ld_mem_a(VIDEO_Y0);
    }
    m.rotulo("hud_y0_pronto");
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    // --- tiles: memcpy de 20 bytes por linha ---
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("hud_tiles_linha");
    m.call_rotulo("hud_fisica");
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    // Fonte: linha (3+VIDEO_LINHA), coluna 6: L = 3*32+6+linha*32.
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..5 {
        m.sla_r(REG_B);
    }
    m.ld_r_imm(REG_A, 3 * 32 + 6);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_L, REG_A);
    // Destino: HUD_BUFFER + linha*32 (byte baixo nao transborda).
    m.ld_r_imm(REG_A, (HUD_BUFFER & 0xff) as u8);
    m.add_a_r(REG_B);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, (HUD_BUFFER >> 8) as u8);
    m.ld_r_imm(REG_B, 20);
    m.rotulo("hud_tiles_copia");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "hud_tiles_copia");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "hud_tiles_linha");
    // --- atributos: tile a tile via janela_byte (VIDEO_MODO=1) ---
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(VIDEO_MODO);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("hud_atributos_linha");
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    // VIDEO_Y = Y0 + linha; destino = HUD_ATRIBUTOS + linha*32.
    m.ld_a_mem(VIDEO_Y0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_r(REG_B);
    m.ld_mem_a(VIDEO_Y);
    m.ld_a_mem(VIDEO_LINHA);
    m.ld_r_r(REG_B, REG_A);
    for _ in 0..5 {
        m.sla_r(REG_B); // B = linha*32
    }
    m.ld_r_imm(REG_A, (HUD_ATRIBUTOS & 0xff) as u8);
    m.add_a_r(REG_B);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_imm(REG_A, (HUD_ATRIBUTOS >> 8) as u8);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("hud_atributos_coluna");
    m.ld_a_mem(VIDEO_X0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.add_a_r(REG_B);
    m.ld_mem_a(VIDEO_X);
    // Cache do quadrante: X impar reusa o atributo do X par anterior
    // (mesma regra da janela principal).
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "hud_atributo_calcula");
    m.ld_a_mem(VIDEO_COLUNA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "hud_atributo_cache");
    m.rotulo("hud_atributo_calcula");
    m.call_rotulo("janela_byte");
    m.ld_mem_a(VIDEO_CACHE_ATRIBUTO);
    m.jp_rotulo("hud_atributo_escreve");
    m.rotulo("hud_atributo_cache");
    m.ld_a_mem(VIDEO_CACHE_ATRIBUTO);
    m.rotulo("hud_atributo_escreve");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_DESTINO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    m.ld_r_r(REG_A, REG_B);
    m.ld_hl_mais_a();
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(20);
    m.jp_cond_rotulo(COND_NZ, "hud_atributos_coluna");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(3);
    m.jp_cond_rotulo(COND_NZ, "hud_atributos_linha");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_MODO);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.or_imm(0x08);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.ret();
    // origem_mudou: A=1 se a origem em tiles da rolagem atual difere da
    // base da ultima copia; A=0 se SCX/SCY finos bastam.
    m.rotulo("origem_mudou");
    // X: (ctrl0*32 + ROLAGEM_X/8) vs BASE_X/8
    m.ld_a_mem(ROLAGEM_X);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    if config.espelhamento != Espelhamento::Horizontal {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "origem_x_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(32);
    m.ld_r_r(REG_B, REG_A);
    }
    m.rotulo("origem_x_pronto");
    m.ld_a_mem(ROLAGEM_BASE_X);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(ROLAGEM_BASE_X + 1);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "origem_x_compara");
    m.ld_r_r(REG_A, REG_C);
    m.add_a_imm(32);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("origem_x_compara");
    m.ld_r_r(REG_A, REG_B);
    m.cp_r(REG_C);
    m.jp_cond_rotulo(COND_NZ, "origem_mudou_sim");
    // Y: (ctrl1*30 + Yef/8) vs BASE_Y/8
    m.ld_a_mem(ROLAGEM_Y);
    m.cp_imm(240);
    m.jp_cond_rotulo(COND_C, "origem_y_ok");
    m.xor_r(REG_A);
    m.rotulo("origem_y_ok");
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    if config.espelhamento != Espelhamento::Vertical {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "origem_y_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(30);
    m.ld_r_r(REG_B, REG_A);
    }
    m.rotulo("origem_y_pronto");
    m.ld_a_mem(ROLAGEM_BASE_Y + 1);
    m.ld_r_r(REG_D, REG_A);
    m.ld_a_mem(ROLAGEM_BASE_Y);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "origem_y_compara");
    m.ld_r_r(REG_A, REG_C);
    m.add_a_imm(32);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("origem_y_compara");
    m.ld_r_r(REG_A, REG_B);
    m.cp_r(REG_C);
    m.jp_cond_rotulo(COND_NZ, "origem_mudou_sim");
    m.xor_r(REG_A);
    m.ret();
    m.rotulo("origem_mudou_sim");
    m.ld_r_imm(REG_A, 1);
    m.ret();

    // Split de rolagem: escrita em $2000/$2005 durante o quadro visivel
    // (LY < 144) muda SCX/SCY na hora, relativo a base da copia da
    // janela. A aritmetica e modulo 256, que e o tamanho do mapa GBC.
    // Excecao: com a faixa de logo ativa a tela e estatica (rolagem
    // zero na decisao) e a escrita de split do jogo -- a mesma
    // maquinaria do HUD fixo + pista rolando, que no titulo dispara
    // no meio do quadro -- so deslocava o BG por algumas linhas:
    // o cursor do menu vazava sob o "PLAY SELECT" e as letras de
    // BG do menu ("E" de SELECT, "A"/"I" de KONAMI) saiam do
    // alinhamento com as letras de sprite. No HUD o split continua
    // valendo, e a pista rola abaixo da faixa como antes.
    m.rotulo("aplicar_rolagem_imediata");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "rolagem_imediata_aplica");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.ret_cond(COND_Z); // faixa de logo: BG parado em SCX=SCY=0
    // Faixa de HUD (etapa 5): base zero por definicao (janela
    // travada na origem da decisao); o split desejado abaixo da
    // faixa e a rolagem fina da pista, agendado para o STAT em
    // LY=24 aplicar na fronteira certa. Aplicar em tempo de
    // logica, fora de fase com o LY, com clamp sem sinal,
    // quantizava delta -1 para 7/8 e alternava SCX 0/7 entre
    // quadros (jitter medido no catalogo). Escrita de rolagem
    // zero e a fase do HUD (NMI), nao split: nao sobrescreve o
    // agendado. Se o LY ja passou da faixa, aplica tambem na
    // hora (a logica atrasada nao espera o proximo quadro).
    m.ld_a_mem(PPU_MASCARA);
    m.bit_r(3, REG_A);
    m.ret_cond(COND_Z);
    m.ld_a_mem(ROLAGEM_X);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_Y);
    m.or_r(REG_B);
    m.ret_cond(COND_Z); // fase do HUD
    m.ld_a_mem(ROLAGEM_X);
    m.and_imm(0x07);
    m.ld_mem_a(SPLIT_SCX);
    m.ld_a_mem(ROLAGEM_Y);
    m.and_imm(0x07);
    m.ld_mem_a(SPLIT_SCY);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(SPLIT_VALIDO);
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(24);
    m.ret_cond(COND_C); // STAT aplica em LY=24
    m.cp_imm(144);
    m.ret_cond(COND_NC); // VBlank: proximo STAT aplica
    m.ld_a_mem(SPLIT_SCX);
    m.ldh_imm_a(0x43);
    m.ld_a_mem(SPLIT_SCY);
    m.ldh_imm_a(0x42);
    m.ret();
    m.rotulo("rolagem_imediata_aplica");
    // Com o BG desligado na mascara, $2006 e enderecamento de VRAM
    // (atualizacao no NMI), nao split: aplicar a "rolagem" derivada
    // do endereco na hora deslocava o SCY para alem da janela
    // copiada e desenhava a barra preta sobre o mapa ANTARCTICA
    // (medido na etapa 5: SCY 0->146 em LY=28 durante as 32
    // escritas $2007 da rota, 23/174 quadros do mapa com barra).
    // O religar do jogo e seguido de $2006/$2005 proprios, e o
    // aplicar_video reaplica a rolagem na apresentacao.
    m.ld_a_mem(PPU_MASCARA);
    m.bit_r(3, REG_A);
    m.ret_cond(COND_Z);
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(144);
    m.ret_cond(COND_NC);
    // SCX = ROLAGEM_X - BASE_X + (BASE_X & 7), SEM limite: split
    // horizontal legitimo passa da folga da janela (teste SCX=40
    // da etapa 5); quem protege o mapa e a guarda de mascara.
    m.ld_a_mem(ROLAGEM_BASE_X);
    m.and_imm(0x07);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_X);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(ROLAGEM_BASE_X);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.sub_r(REG_D);
    m.add_a_r(REG_B);
    m.ldh_imm_a(0x43);
    // SCY = Y_efetivo + (ctrl bit1 ? 240 : 0) - BASE_Y + (BASE_Y & 7),
    // clamp com sinal para 0-8.
    m.ld_a_mem(ROLAGEM_BASE_Y);
    m.and_imm(0x07);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_Y);
    m.cp_imm(240);
    m.jp_cond_rotulo(COND_C, "split_y_ok");
    m.xor_r(REG_A);
    m.rotulo("split_y_ok");
    m.ld_r_r(REG_C, REG_A);
    if config.espelhamento != Espelhamento::Vertical {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "split_y_sem_nt");
    m.ld_r_r(REG_A, REG_C);
    m.add_a_imm(240);
    m.ld_r_r(REG_C, REG_A);
    }
    m.rotulo("split_y_sem_nt");
    m.ld_a_mem(ROLAGEM_BASE_Y);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.sub_r(REG_D);
    m.add_a_r(REG_B);
    m.call_rotulo("clamp_sinal_8");
    m.ldh_imm_a(0x42);
    m.ret();
    // clamp_sinal_8: A com sinal -> 0..8 (folga vertical da
    // janela em qualquer cena; delta negativo vira 0, nao 8).
    m.rotulo("clamp_sinal_8");
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_Z, "clamp8_positivo");
    m.xor_r(REG_A);
    m.ret();
    m.rotulo("clamp8_positivo");
    m.cp_imm(9);
    m.ret_cond(COND_C);
    m.ld_r_imm(REG_A, 8);
    m.ret();

    // Paletas (etapa 5): so os slots sujos da mascara sao
    // escritos (BCPS/OCPS com indice por slot), byte da mascara
    // zerado pula 8 slots de uma vez (varrer 32 slots custava
    // ~1600 dots e empurrava o GDMA seguinte para o modo 3, onde
    // a transferencia se perde). Cor 0 de cada paleta e a cor de
    // fundo universal; BG desligado na mascara efetiva forca as
    // paletas de BG ao backdrop (mudanca de modo suja os 16 slots
    // de BG uma vez).
    m.rotulo("aplicar_paletas");
    m.ld_a_mem(MASCARA_EFETIVA);
    m.bit_r(3, REG_A);
    m.ld_r_imm(REG_A, 0);
    m.jp_cond_rotulo(COND_NZ, "paleta_modo_pronto");
    m.ld_r_imm(REG_A, 1);
    m.rotulo("paleta_modo_pronto");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PALETA_MODO_BACKDROP);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "paleta_modo_igual");
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(PALETA_MODO_BACKDROP);
    m.ld_r_imm(REG_A, 0xff);
    m.ld_mem_a(PALETA_SUJA_MASK);
    m.ld_mem_a(PALETA_SUJA_MASK + 1);
    m.rotulo("paleta_modo_igual");
    m.xor_r(REG_A);
    m.ld_mem_a(PALETA_BYTE);
    m.rotulo("paleta_byte_laco");
    // Fora do VBlank a escrita de paleta e ignorada: para e
    // mantem a mascara (a apresentacao rearma no proximo VBlank).
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(144);
    m.ret_cond(COND_C);
    m.ld_a_mem(PALETA_BYTE);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(PALETA_SUJA_MASK);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "paleta_byte_proximo");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(PALETA_BIT);
    m.rotulo("paleta_bit_laco");
    // Bit sujo neste slot?
    m.ld_a_mem(PALETA_BYTE);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(PALETA_SUJA_MASK);
    m.add_hl_de();
    m.ld_a_mem(PALETA_BIT);
    m.ld_r_r(REG_C, REG_A);
    m.and_r(REG_HL);
    m.jp_cond_rotulo(COND_Z, "paleta_bit_proximo");
    // Limpa o bit antes de escrever (escrita concorrente do jogo
    // durante a ISR volta a sujar e nao se perde).
    m.ld_r_r(REG_A, REG_C);
    m.cpl();
    m.and_r(REG_HL);
    m.ld_r_r(REG_HL, REG_A);
    // Slot = byte*8 + posicao do bit.
    m.ld_a_mem(PALETA_BYTE);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PALETA_BIT);
    m.ld_r_r(REG_C, REG_A);
    m.xor_r(REG_A);
    m.rotulo("paleta_bit_posicao");
    m.srl_r(REG_C);
    m.jp_cond_rotulo(COND_C, "paleta_bit_posicao_pronta");
    m.inc_r(REG_A);
    m.jp_rotulo("paleta_bit_posicao");
    m.rotulo("paleta_bit_posicao_pronta");
    m.add_a_r(REG_B);
    m.ld_mem_a(PALETA_SLOT);
    m.ld_mem_a(PALETA_SLOT_ORIGINAL); // slot original p/ BCPS/OCPS
    // Indice efetivo da cor.
    m.cp_imm(16);
    m.jp_cond_rotulo(COND_NC, "paleta_slot_sprite");
    m.ld_a_mem(PALETA_MODO_BACKDROP);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "paleta_slot_backdrop");
    m.rotulo("paleta_slot_sprite");
    m.ld_a_mem(PALETA_SLOT);
    m.and_imm(0x03);
    m.jp_cond_rotulo(COND_Z, "paleta_slot_backdrop");
    m.jp_rotulo("paleta_slot_cor");
    m.rotulo("paleta_slot_backdrop");
    m.xor_r(REG_A);
    m.ld_mem_a(PALETA_SLOT); // cor 0 universal: sombra do slot 0
    m.rotulo("paleta_slot_cor");
    m.ld_a_mem(PALETA_SLOT);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_imm(PALETA_RGB_SOMBRA);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_E, REG_A);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_D, REG_A);
    // BCPS/OCPS indexam BYTES: (slot & 15)*2 | $80 (auto-inc
    // leva do baixo para o alto); escreve baixo/alto.
    m.ld_a_mem(PALETA_SLOT_ORIGINAL);
    m.cp_imm(16);
    m.jp_cond_rotulo(COND_NC, "paleta_slot_ocps");
    m.and_imm(0x0f);
    m.add_a_r(REG_A);
    m.or_imm(0x80);
    m.ldh_imm_a(0x68);
    m.ld_r_r(REG_A, REG_E);
    m.ldh_imm_a(0x69);
    m.ld_r_r(REG_A, REG_D);
    m.ldh_imm_a(0x69);
    m.jp_rotulo("paleta_bit_proximo");
    m.rotulo("paleta_slot_ocps");
    m.and_imm(0x0f);
    m.add_a_r(REG_A);
    m.or_imm(0x80);
    m.ldh_imm_a(0x6a);
    m.ld_r_r(REG_A, REG_E);
    m.ldh_imm_a(0x6b);
    m.ld_r_r(REG_A, REG_D);
    m.ldh_imm_a(0x6b);
    m.rotulo("paleta_bit_proximo");
    m.ld_a_mem(PALETA_BIT);
    m.add_a_r(REG_A);
    m.ld_mem_a(PALETA_BIT);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "paleta_bit_laco");
    m.rotulo("paleta_byte_proximo");
    m.ld_a_mem(PALETA_BYTE);
    m.inc_r(REG_A);
    m.ld_mem_a(PALETA_BYTE);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "paleta_byte_laco");
    m.ret();

    // OAM: seleciona ate 40 sprites visiveis no corte entre os 64 do
    // NES, na ordem da OAM (prioridade preservada). Cortar os 24
    // ultimos sem olhar perdia o pinguim e a foca do Antarctic, que
    // moram nos indices 39-63, enquanto os primeiros sao marcadores
    // fora do corte (sprite 0 do split, nuvens atras do ceu).
    // oam_assinatura_atual: A = modo | (ctrl & 0x28); destroi B.
    m.rotulo("oam_assinatura_atual");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "oam_assinatura_sem_faixa");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.ld_r_imm(REG_A, 1);
    m.jp_cond_rotulo(COND_Z, "oam_assinatura_ctrl");
    m.ld_r_imm(REG_A, 2);
    m.jp_rotulo("oam_assinatura_ctrl");
    m.rotulo("oam_assinatura_sem_faixa");
    // Modo 3: cena estatica sem faixa e sem rolagem, corte Y
    // centrado (48 px) em vez dos 80 px da cena rolando; a
    // assinatura separa os dois para o sprite acompanhar o BG
    // na troca de cena (etapa 15, mapa ANTARCTICA).
    m.ld_a_mem(ROLAGEM_X);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_Y);
    m.or_r(REG_B);
    m.ld_r_imm(REG_A, 3);
    m.jp_cond_rotulo(COND_Z, "oam_assinatura_ctrl");
    m.xor_r(REG_A);
    m.rotulo("oam_assinatura_ctrl");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_CTRL);
    m.and_imm(0x28);
    m.or_r(REG_B);
    m.ret();

    m.rotulo("aplicar_oam");
    // Assinatura amostrada no inicio: se a ISR trocar a faixa no
    // meio da conversao, o buffer sai no modo antigo e a
    // assinatura antiga faz o proximo aplicar_video reconverter.
    m.call_rotulo("oam_assinatura_atual");
    m.ld_mem_a(OAM_ASSINATURA);
    m.ld_hl_imm(OAM_NES);
    m.ld_de_imm(OAM_BUFFER_GBC);
    m.ld_r_imm(REG_B, 64);
    // Etapa 11: modo decidido uma vez e um unico laco
    // parametrizado (titulo/HUD/sem HUD x 8x8/8x16). As seis
    // variantes especializadas da etapa 7 nao cabiam mais no
    // banco 0 com a faixa e a OAM incremental; a conversao agora
    // e pulada quando a OAM nao muda, entao o custo extra de ler
    // os parametros por sprite so aparece quando ela muda. Os
    // limiares combinam o corte padrao com o descarte sob a faixa:
    // - titulo (faixa linha 9): Y em [96,240), deslocamento -55
    //   (cursor do menu acompanha a janela do titulo);
    // - HUD partida: Y em [96,223) em 8x8, [88,223) em 8x16
    //   (inteiramente sob a faixa de 24 px descarta), -63;
    // - sem HUD rolando: Y em [72,223), -63; sem HUD estatica
    //   (corte centrado, etapa 15): Y em [40,223), -31.
    // X em [41,208), -40, nas tres. Ordem e teto de 40 iguais.
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(5, REG_A);
    m.jp_cond_rotulo(COND_NZ, "oam_modo_8x16");
    m.and_imm(0x08);
    m.ld_mem_a(OAM_BANCO); // banco VRAM do 8x8 (ctrl bit3)
    m.xor_r(REG_A);
    m.ld_mem_a(OAM_8X16);
    m.jp_rotulo("oam_parametros");
    m.rotulo("oam_modo_8x16");
    m.ld_r_imm(REG_A, 0x20);
    m.ld_mem_a(OAM_8X16);
    m.rotulo("oam_parametros");
    m.ld_r_imm(REG_A, 223);
    m.ld_mem_a(OAM_Y_MAX);
    m.ld_r_imm(REG_A, 63);
    m.ld_mem_a(OAM_DESLOCAMENTO_Y);
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "oam_sem_hud");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_Z, "oam_titulo");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo
        && config.texto_sprite_quantidade > 0
    {
        m.ld_a_mem(OAM_BANCO);
        m.or_imm(0x01);
        m.ld_mem_a(OAM_BANCO);
    }
    m.ld_a_mem(OAM_8X16);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.and_imm(0x20);
    } else {
        m.or_r(REG_A);
    }
    m.jp_cond_rotulo(COND_NZ, "oam_hud_8x16");
    m.ld_r_imm(REG_A, 96);
    m.jp_rotulo("oam_y_min_pronto");
    m.rotulo("oam_hud_8x16");
    m.ld_r_imm(REG_A, 88);
    m.jp_rotulo("oam_y_min_pronto");
    m.rotulo("oam_sem_hud");
    // Cena estatica (corte centrado de 48 px): deslocamento e
    // limiar sobem 32 px junto com o BG (etapa 15).
    m.ld_a_mem(ROLAGEM_X);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_Y);
    m.or_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "oam_sem_hud_rolando");
    m.ld_r_imm(REG_A, 31); // 63 - 32
    m.ld_mem_a(OAM_DESLOCAMENTO_Y);
    m.ld_r_imm(REG_A, 40); // 72 - 32
    m.jp_rotulo("oam_y_min_pronto");
    m.rotulo("oam_sem_hud_rolando");
    m.ld_r_imm(REG_A, 72);
    m.jp_rotulo("oam_y_min_pronto");
    m.rotulo("oam_titulo");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.ld_a_mem(OAM_8X16);
        m.or_imm(0x01);
        m.ld_mem_a(OAM_8X16);
    }
    m.ld_r_imm(REG_A, 240);
    m.ld_mem_a(OAM_Y_MAX);
    m.ld_r_imm(REG_A, 55);
    m.ld_mem_a(OAM_DESLOCAMENTO_Y);
    m.ld_r_imm(REG_A, 96);
    m.rotulo("oam_y_min_pronto");
    m.ld_mem_a(OAM_Y_MIN);
    m.rotulo("oam_laco");
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo
        && config.texto_sprite_quantidade > 0
    {
        // Texto em sprite do HUD (etapa 12, ex. "km"): mantido e
        // reposicionado para o destino do campo refluido, com a
        // paleta de sprite original. Os demais sprites sob a faixa
        // continuam descartados pelo corte de Y abaixo.
        m.ld_a_mem(OAM_BANCO);
        m.and_imm(0x01);
        m.jp_cond_rotulo(COND_Z, "oam_laco_normal");
        m.ld_r_r(REG_A, REG_HL); // Y do NES
        m.cp_imm(config.hud_linha * 8);
        m.jp_cond_rotulo(COND_C, "oam_laco_normal");
        m.cp_imm((config.hud_linha + 3) * 8);
        m.jp_cond_rotulo(COND_NC, "oam_laco_normal");
        m.inc_hl();
        m.ld_r_r(REG_A, REG_HL); // tile
        m.dec_hl();
        for indice in 0..config.texto_sprite_quantidade as usize {
            let tile = config.texto_sprite_tiles[indice];
            let (destino_x, destino_y) = config.texto_sprite_destinos[indice];
            m.cp_imm(tile);
            m.jp_cond_rotulo(COND_NZ, &format!("oam_texto_sprite_nao{indice}"));
            m.ld_r_imm(REG_A, destino_y + 16);
            m.ld_de_a();
            m.inc_de();
            m.ld_r_imm(REG_A, destino_x + 8);
            m.ld_de_a();
            m.inc_de();
            m.ld_r_imm(REG_A, tile);
            m.ld_de_a();
            m.inc_de();
            m.ld_r_imm(REG_A, config.texto_sprite_atributo);
            m.ld_de_a();
            m.inc_de();
            m.ld_r_r(REG_A, REG_L);
            m.add_a_imm(4);
            m.ld_r_r(REG_L, REG_A);
            m.ld_r_r(REG_A, REG_E);
            m.cp_imm((OAM_BUFFER_GBC & 0xff) as u8 + 160);
            m.jp_cond_rotulo(COND_NC, "oam_pronto");
            m.jp_rotulo("oam_proximo");
            m.rotulo(&format!("oam_texto_sprite_nao{indice}"));
            m.inc_hl();
            m.ld_r_r(REG_A, REG_HL);
            m.dec_hl();
        }
        m.rotulo("oam_laco_normal");
    }
    m.ld_a_hl_mais(); // Y do NES
    m.ld_r_r(REG_C, REG_A);
    // Rejeita Y < Y_MIN: com A=Y_MIN e C=Y, CP C da carry se
    // Y_MIN<Y e zero se iguais; fora e o restante (sem carry e
    // sem zero).
    m.ld_a_mem(OAM_Y_MIN);
    m.cp_r(REG_C);
    m.jp_cond_rotulo(COND_C, "oam_y_min_ok");
    m.jp_cond_rotulo(COND_Z, "oam_y_min_ok");
    m.jp_rotulo("oam_fora");
    m.rotulo("oam_y_min_ok");
    // Rejeita Y >= Y_MAX: com A=Y_MAX e C=Y, aceita so sem carry
    // e sem zero (Y_MAX>Y).
    m.ld_a_mem(OAM_Y_MAX);
    m.cp_r(REG_C);
    m.jp_cond_rotulo(COND_C, "oam_fora");
    m.jp_cond_rotulo(COND_Z, "oam_fora");
    // Y - deslocamento = Y + (-deslocamento).
    m.ld_a_mem(OAM_DESLOCAMENTO_Y);
    m.cpl();
    m.inc_r(REG_A);
    m.add_a_r(REG_C);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        // Logo refluido ocupa uma linha a mais: sprites do titulo
        // abaixo da faixa descem 8 px junto com o BG (copyright e
        // menu alinham de novo; nada vaza sobre o logo).
        m.ld_r_r(REG_C, REG_A);
        m.ld_a_mem(OAM_8X16);
        m.and_imm(0x01);
        m.jp_cond_rotulo(COND_Z, "oam_y_pronto");
        m.ld_r_r(REG_A, REG_C);
        m.cp_imm(48); // tela 32: vazamento sobre o logo
        m.jp_cond_rotulo(COND_C, "oam_y_pronto");
        m.cp_imm(56); // tela 40: copyright
        m.jp_cond_rotulo(COND_C, "oam_fora");
        m.cp_imm(72); // menu nao desloca (STAT sobe o BG)
        m.jp_cond_rotulo(COND_NC, "oam_y_pronto");
        m.add_a_imm(8);
        m.ld_r_r(REG_C, REG_A);
        m.rotulo("oam_y_pronto");
        m.ld_r_r(REG_A, REG_C);
    }
    m.ld_de_a();
    m.inc_de();
    m.ld_a_hl_mais(); // tile
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_hl_mais(); // atributos NES
    m.ldh_imm_a((TEMP3 & 0xff) as u8);
    m.ld_a_hl_mais(); // X
    m.cp_imm(41);
    m.jp_cond_rotulo(COND_C, "oam_proximo_dec"); // esquerda do corte
    m.cp_imm(208);
    m.jp_cond_rotulo(COND_NC, "oam_proximo_dec"); // direita do corte
    m.sub_imm(40); // X NES + 8 - 48
    m.ld_de_a();
    m.inc_de();
    m.ld_a_mem(OAM_8X16);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.and_imm(0x20);
    } else {
        m.or_r(REG_A);
    }
    m.jp_cond_rotulo(COND_Z, "oam_tile_8x8");
    // Par 8x16: bit0 do tile vira banco, tile par no GBC.
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x01);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_mem_a(VIDEO_TEMP2); // banco deste sprite
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0xfe);
    m.jp_rotulo("oam_tile_pronto");
    m.rotulo("oam_tile_8x8");
    m.ld_r_r(REG_A, REG_C);
    m.rotulo("oam_tile_pronto");
    m.ld_de_a(); // tile
    m.inc_de();
    // Atributo GBC inline: paleta bits0-1, flip X bit6->5,
    // flip Y bit7->6, prioridade bit5->7 (TEMP3 = atributo NES).
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.and_imm(0x03);
    m.ld_r_r(REG_C, REG_A);
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.and_imm(0x40);
    m.rrca();
    m.or_r(REG_C);
    m.ld_r_r(REG_C, REG_A);
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.and_imm(0x80);
    m.rrca();
    m.or_r(REG_C);
    m.ld_r_r(REG_C, REG_A);
    m.ldh_a_imm((TEMP3 & 0xff) as u8);
    m.and_imm(0x20);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.or_r(REG_C);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(OAM_8X16);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.and_imm(0x20);
    } else {
        m.or_r(REG_A);
    }
    m.jp_cond_rotulo(COND_Z, "oam_banco_8x8");
    m.ld_a_mem(VIDEO_TEMP2);
    m.jp_rotulo("oam_banco_pronto");
    m.rotulo("oam_banco_8x8");
    m.ld_a_mem(OAM_BANCO);
    if config.apresentacao == ModoApresentacaoRuntime::Refluxo {
        m.and_imm(0xf8);
    }
    m.rotulo("oam_banco_pronto");
    m.or_r(REG_C);
    m.ld_de_a(); // atributo
    m.inc_de();
    // 40 mantidos = buffer cheio; para de varrer.
    m.ld_r_r(REG_A, REG_E);
    m.cp_imm((OAM_BUFFER_GBC & 0xff) as u8 + 160);
    m.jp_cond_rotulo(COND_NC, "oam_pronto");
    m.rotulo("oam_proximo");
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "oam_laco");
    m.jp_rotulo("oam_preenche");
    m.rotulo("oam_proximo_dec");
    m.dec_de(); // desfaz o Y especulativo
    m.jp_rotulo("oam_proximo");
    m.rotulo("oam_fora");
    m.ld_r_r(REG_A, REG_L);
    m.add_a_imm(3); // pula tile/atributos/X (buffer nao cruza pagina)
    m.ld_r_r(REG_L, REG_A);
    m.jp_rotulo("oam_proximo");
    m.rotulo("oam_preenche");
    // Completa os 40 slots com sprites escondidos (Y=0).
    m.ld_r_r(REG_A, REG_E);
    m.cp_imm((OAM_BUFFER_GBC & 0xff) as u8 + 160);
    m.jp_cond_rotulo(COND_NC, "oam_pronto");
    m.xor_r(REG_A);
    for _ in 0..4 {
        m.ld_de_a();
        m.inc_r(REG_E); // buffer nao cruza pagina (CF00+160)
    }
    m.jp_rotulo("oam_preenche");
    m.rotulo("oam_pronto");
    // O DMA FF46 do buffer convertido dispara na rotina_vblank,
    // junto com o resto da apresentacao assincrona.
    m.ret();

    montar_refluxo(m, config);
    montar_copiar_janela(m, config);
}

// Construtor do refluxo (etapa 12): mapa da Window direto para os
// tiles CHR originais (sem sinal, banco VRAM pela pattern table),
// campos indivisiveis nas posicoes decididas no PC. So mapa e
// atributos transferem (128+128 bytes); nenhum tile e renderizado
// nem comprimido, entao o contador nao adia sob backlog e o VBlank
// sobra para a janela do cenario (buracos aparecem na hora).
fn montar_refluxo(m: &mut Montador, config: ConfigRuntime) {
    if config.apresentacao != ModoApresentacaoRuntime::Refluxo {
        return;
    }
    // refluxo_contador_direto: sob backlog, copia so os campos da
    // linha do contador (linha relativa 1) da sombra para o mapa
    // destino, sem comparar/cache/construir tudo. O cache fica
    // velho de proposito: a proxima preparacao completa compara,
    // detecta e reconstrói igual. Contador em <= 2 VBlanks.
    m.rotulo("refluxo_contador_direto");
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.ld_a_mem(FAIXA_PENDENTE);
    m.bit_r(4, REG_A);
    m.ret_cond(COND_Z); // mapa ainda nao escrito: completo cuida
    {
        let mut mascara_destino = 0u8;
        for (indice, campo) in config
            .hud_campos
            .iter()
            .take(config.hud_campos_quantidade as usize)
            .enumerate()
        {
            if campo.linha_relativa != 1 {
                continue;
            }
            mascara_destino |= 1 << campo.destino_linha;
            let fonte = (config.hud_linha as u16 + 1) * 32 + campo.coluna as u16;
            m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
            m.ldh_imm_a(0x70);
            m.ld_a_mem(FAIXA_FISICA);
            m.add_a_r(REG_A);
            m.add_a_r(REG_A);
            m.add_a_imm(0xd0 + (fonte >> 8) as u8);
            m.ld_r_r(REG_H, REG_A);
            m.ld_r_imm(REG_L, (fonte & 0xff) as u8);
            m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
            m.ld_r_imm(REG_B, campo.largura);
            let rotulo = format!("refluxo_contador_le{indice}");
            m.rotulo(&rotulo);
            m.ld_a_hl_mais();
            m.ld_de_a();
            m.inc_de();
            m.dec_r(REG_B);
            m.jp_cond_rotulo(COND_NZ, &rotulo);
            m.ld_r_imm(REG_A, 1);
            m.ldh_imm_a(0x70);
            m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
            m.ld_de_imm(
                HUD_BUFFER
                    + campo.destino_linha as u16 * 32
                    + campo.destino_coluna as u16,
            );
            m.ld_r_imm(REG_B, campo.largura);
            let rotulo = format!("refluxo_contador_escreve{indice}");
            m.rotulo(&rotulo);
            m.ld_a_hl_mais();
            m.ld_de_a();
            m.inc_de();
            m.dec_r(REG_B);
            m.jp_cond_rotulo(COND_NZ, &rotulo);
        }
        if mascara_destino != 0 {
            m.ld_a_mem(FAIXA_PENDENTE);
            m.or_imm(mascara_destino);
            m.ld_mem_a(FAIXA_PENDENTE);
        }
    }
    m.ret();
    m.rotulo("refluxo_construir");
    // Construtor especializado no PC: campos sao constantes da
    // conversao, entao o runtime nao interpreta tabela nem calcula
    // offsets por celula. Completo na retrava/troca de sabor;
    // senao so campos das linhas fonte sujas reconstroem.
    m.ld_a_mem(FAIXA_PENDENTE);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_Z, "refluxo_completo");
    m.ld_a_mem(FAIXA_LINHA_SUJA);
    m.cp_imm(7);
    m.jp_cond_rotulo(COND_Z, "refluxo_completo");
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_RASCUNHO + 15); // completo = 0
    m.ld_mem_a(FAIXA_RASCUNHO + 13); // linhas destino
    m.ld_a_mem(FAIXA_PENDENTE);
    m.bit_r(3, REG_A);
    m.ld_r_imm(REG_A, 0);
    m.jp_cond_rotulo(COND_Z, "refluxo_attrs_flag");
    m.inc_r(REG_A);
    m.rotulo("refluxo_attrs_flag");
    m.ld_mem_a(FAIXA_RASCUNHO + 14); // atributos fonte mudaram
    m.jp_rotulo("refluxo_sabor");
    m.rotulo("refluxo_completo");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(FAIXA_RASCUNHO + 15);
    m.ld_mem_a(FAIXA_RASCUNHO + 14);
    m.ld_r_imm(REG_A, 0x0f);
    m.ld_mem_a(FAIXA_RASCUNHO + 13);
    m.ld_hl_imm(HUD_BUFFER);
    m.ld_r_imm(REG_B, 128);
    m.ld_r_imm(REG_A, config.tile_vazio);
    m.rotulo("refluxo_limpa_mapa");
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "refluxo_limpa_mapa");
    m.ld_a_mem(FAIXA_RESPIRO_PALETA);
    m.cp_imm(0xff);
    m.jp_cond_rotulo(COND_NZ, "refluxo_respiro_paleta_ok");
    m.xor_r(REG_A);
    m.rotulo("refluxo_respiro_paleta_ok");
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(FAIXA_PADRAO);
    m.rrca();
    m.or_r(REG_C);
    m.or_imm(0x80);
    m.ld_r_r(REG_C, REG_A);
    m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.ld_r_imm(REG_B, 80);
    m.rotulo("refluxo_limpa_attrs");
    m.ld_r_r(REG_A, REG_C);
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "refluxo_limpa_attrs");
    m.rotulo("refluxo_sabor");
    m.ld_a_mem(FAIXA_LINHA);
    m.cp_imm(config.logo_linha);
    m.jp_cond_rotulo(COND_Z, "refluxo_campos_logo_faz");
    for (sabor, campos, quantidade, linha_base) in [
        ("hud", &config.hud_campos, config.hud_campos_quantidade, config.hud_linha),
        ("logo", &config.logo_campos, config.logo_campos_quantidade, config.logo_linha),
    ] {
        if sabor == "logo" {
            m.rotulo("refluxo_campos_logo_faz");
        }
        for (indice, campo) in campos.iter().take(quantidade as usize).enumerate() {
            let fim = format!("refluxo_{sabor}_campo{indice}_fim");
            m.ld_a_mem(FAIXA_RASCUNHO + 15);
            m.or_r(REG_A);
            m.jp_cond_rotulo(COND_NZ, &format!("refluxo_{sabor}_campo{indice}_faz"));
            m.ld_a_mem(FAIXA_LINHA_SUJA);
            let mascara = (1u8 << campo.linha_relativa)
                | if campo.altura == 2 { 1u8 << (campo.linha_relativa + 1) } else { 0 };
            m.and_imm(mascara);
            m.jp_cond_rotulo(COND_Z, &fim);
            m.rotulo(&format!("refluxo_{sabor}_campo{indice}_faz"));
            // Marca linhas destino.
            let mascara_destino = (1u8 << campo.destino_linha)
                | if campo.altura == 2 { 1u8 << (campo.destino_linha + 1) } else { 0 };
            m.ld_a_mem(FAIXA_RASCUNHO + 13);
            m.or_imm(mascara_destino);
            m.ld_mem_a(FAIXA_RASCUNHO + 13);
            for altura in 0..campo.altura {
                let fonte = FAIXA_CACHE
                    + (campo.linha_relativa as u16 + altura as u16) * 32
                    + campo.coluna as u16;
                let destino = HUD_BUFFER
                    + (campo.destino_linha as u16 + altura as u16) * 32
                    + campo.destino_coluna as u16;
                m.ld_hl_imm(fonte);
                m.ld_de_imm(destino);
                m.ld_r_imm(REG_B, campo.largura);
                let rotulo_tiles = format!("refluxo_{sabor}_campo{indice}_tiles{altura}");
                m.rotulo(&rotulo_tiles);
                m.ld_a_hl_mais();
                m.ld_de_a();
                m.inc_de();
                m.dec_r(REG_B);
                m.jp_cond_rotulo(COND_NZ, &rotulo_tiles);
                // Atributos: so completo ou atributo fonte mudou.
                m.ld_a_mem(FAIXA_RASCUNHO + 14);
                m.or_r(REG_A);
                m.jp_cond_rotulo(
                    COND_Z,
                    &format!("refluxo_{sabor}_campo{indice}_attr{altura}_fim"),
                );
                m.ld_hl_imm(
                    FAIXA_ATRIBUTOS_RASCUNHO
                        + (campo.destino_linha as u16 + altura as u16) * 20
                        + campo.destino_coluna as u16,
                );
                let mut ultimo_attr: Option<(u16, u8)> = None;
                for i in 0..campo.largura {
                    let coluna_fonte = campo.coluna + i;
                    let attr_fonte = FAIXA_CACHE
                        + 96
                        + (campo.linha_relativa as u16 + altura as u16) * 8
                        + (coluna_fonte / 4) as u16;
                    let deslocamento = (((linha_base + campo.linha_relativa + altura) & 2) << 1)
                        | (coluna_fonte & 2);
                    if ultimo_attr != Some((attr_fonte, deslocamento)) {
                        m.ld_a_mem(attr_fonte);
                        for _ in 0..deslocamento {
                            m.srl_r(REG_A);
                        }
                        m.and_imm(0x03);
                        m.ld_r_r(REG_C, REG_A);
                        m.ld_a_mem(FAIXA_PADRAO);
                        m.rrca();
                        m.or_r(REG_C);
                        m.or_imm(0x80);
                        m.ld_r_r(REG_C, REG_A);
                        ultimo_attr = Some((attr_fonte, deslocamento));
                    }
                    m.ld_r_r(REG_A, REG_C);
                    m.ld_hl_mais_a();
                }
                m.rotulo(&format!("refluxo_{sabor}_campo{indice}_attr{altura}_fim"));
            }
            m.rotulo(&fim);
        }
        m.jp_rotulo("refluxo_attrs_copia");
    }
    m.rotulo("refluxo_attrs_copia");
    m.ld_a_mem(FAIXA_RASCUNHO + 14);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "refluxo_pendente_marca");
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    for linha in 0..4u16 {
        m.ld_a_mem(FAIXA_RASCUNHO + 13);
        m.bit_r(linha as u8, REG_A);
        m.jp_cond_rotulo(COND_Z, &format!("refluxo_attrs_sem_linha{linha}"));
        m.ld_hl_imm(FAIXA_ATRIBUTOS_RASCUNHO + linha * 20);
        m.ld_de_imm(HUD_ATRIBUTOS + linha * 32);
        m.ld_r_imm(REG_B, 20);
        let rotulo_attrs = format!("refluxo_attrs_copia_linha{linha}");
        m.rotulo(&rotulo_attrs);
        m.ld_a_hl_mais();
        m.ld_de_a();
        m.inc_de();
        m.dec_r(REG_B);
        m.jp_cond_rotulo(COND_NZ, &rotulo_attrs);
        m.rotulo(&format!("refluxo_attrs_sem_linha{linha}"));
    }
    m.rotulo("refluxo_pendente_marca");
    m.ld_a_mem(FAIXA_PENDENTE);
    m.and_imm(0xd0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_RASCUNHO + 14);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.jp_cond_rotulo(COND_Z, "refluxo_pendente_sem_attrs");
    m.or_imm(0x20);
    m.rotulo("refluxo_pendente_sem_attrs");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(FAIXA_RASCUNHO + 13);
    m.or_r(REG_B);
    m.or_imm(0x10);
    m.ld_mem_a(FAIXA_PENDENTE);
    m.xor_r(REG_A);
    m.ld_mem_a(FAIXA_PREPARANDO);
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.ret();
}


fn montar_copiar_janela(m: &mut Montador, config: ConfigRuntime) {
    let (largura, altura): (u8, u8) = match config.espelhamento {
        Espelhamento::Horizontal => (32, 60),
        Espelhamento::Vertical => (64, 30),
        Espelhamento::QuatroTelas => (64, 60),
    };
    // Copia 21x19 tiles (ou atributos, VIDEO_MODO=1) da janela virtual
    // que comeca no tile da rolagem para o mapa $9800 do GBC.
    m.rotulo("copiar_janela");
    // Com faixa ativa a origem e a travada na decisao (rolagem
    // zero), nao a sombra amostrada na fase do split.
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_origem_sombra");
    m.ld_a_mem(FAIXA_X0);
    m.ld_mem_a(VIDEO_X0);
    m.ld_a_mem(FAIXA_Y0);
    m.ld_mem_a(VIDEO_Y0);
    m.jp_rotulo("janela_origem_pronta");
    m.rotulo("janela_origem_sombra");
    // Tile inicial X: (ctrl bit0 ? 32 : 0) + ROLAGEM_X/8.
    m.ld_a_mem(ROLAGEM_X);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    if largura > 32 {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_x_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(32);
    m.ld_r_r(REG_B, REG_A);
    }
    m.rotulo("janela_x_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(6); // corte centrado: (256-160)/2 = 48 px
    m.cp_imm(largura);
    m.jp_cond_rotulo(COND_C, "janela_x0_ok");
    m.sub_imm(largura);
    m.rotulo("janela_x0_ok");
    m.ld_mem_a(VIDEO_X0);
    // Tile inicial Y: (ctrl bit1 ? 30 : 0) + ROLAGEM_Y/8 (Y>=240 vira 0
    // na pratica dos jogos; aqui limitamos a 29 para nao sair do mapa).
    m.ld_a_mem(ROLAGEM_Y);
    m.cp_imm(240);
    m.jp_cond_rotulo(COND_C, "janela_y_ok");
    m.xor_r(REG_A);
    m.rotulo("janela_y_ok");
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    if altura > 30 {
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_y_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(30);
    m.ld_r_r(REG_B, REG_A);
    }
    m.rotulo("janela_y_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(altura);
    m.jp_cond_rotulo(COND_C, "janela_y0_ok");
    m.sub_imm(altura);
    m.rotulo("janela_y0_ok");
    // Corte Y: cena rolando ou com faixa usa 80 px (horizonte e
    // pinguim visiveis na partida). Cena estatica sem faixa e sem
    // rolagem (mapa ANTARCTICA, telas de texto/mapa em geral) usa
    // o corte centrado de 48 px, como o X: com 80 px o mapa
    // perdia a moldura de cima e o topo do continente e sobrava
    // faixa preta embaixo (etapa 15). Sprites acompanham pelo
    // modo estatico da assinatura da OAM (ver aplicar_oam).
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_X);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(ROLAGEM_Y);
    m.or_r(REG_C);
    m.ld_r_r(REG_A, REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_y0_rolando");
    m.add_a_imm(6); // corte centrado: (240-144)/2 = 48 px
    m.jp_rotulo("janela_y0_corte");
    m.rotulo("janela_y0_rolando");
    m.add_a_imm(10); // corte Y de 80 px: horizonte e pinguim visiveis
    m.rotulo("janela_y0_corte");
    m.cp_imm(altura);
    m.jp_cond_rotulo(COND_C, "janela_y0_corte_ok");
    m.sub_imm(altura);
    m.rotulo("janela_y0_corte_ok");
    m.ld_mem_a(VIDEO_Y0);
    m.rotulo("janela_origem_pronta");
    // Janela incremental (so tiles): mesma origem da ultima copia
    // e lista de sujos sem estouro -> reaplica so os tiles que
    // mudaram no buffer. O buffer resultante e identico ao da
    // copia completa: a sombra so muda por escrever_ppu_dados,
    // que registra cada byte alterado, e tile fora da janela nao
    // aparece no buffer de nenhum dos dois jeitos.
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_completa");
    m.ld_a_mem(JANELA_SUJOS_ESTOURO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_completa");
    m.ld_a_mem(VIDEO_X0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(JANELA_X0_ANTERIOR);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_completa");
    m.ld_a_mem(VIDEO_Y0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(JANELA_Y0_ANTERIOR);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_completa");
    m.ld_a_mem(HUD_ATIVO);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(JANELA_HUD_ANTERIOR);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_completa");
    // Aplica a lista.
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_hl_imm(JANELA_LISTA_SUJOS);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(JANELA_SUJO_PTR);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(JANELA_SUJO_PTR + 1);
    m.rotulo("janela_incremental_laco");
    m.ld_a_mem(JANELA_SUJOS);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_incremental_pronta");
    m.dec_r(REG_A);
    m.ld_mem_a(JANELA_SUJOS);
    m.ld_a_mem(JANELA_SUJO_PTR);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(JANELA_SUJO_PTR + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_mem_a(VIDEO_X);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_mem_a(VIDEO_Y);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(JANELA_SUJO_PTR);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(JANELA_SUJO_PTR + 1);
    // coluna destino = (vx - X0) mod largura; fora de 0-20 nao aparece
    m.ld_a_mem(VIDEO_X0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_X);
    m.sub_r(REG_B);
    m.cp_imm(largura);
    m.jp_cond_rotulo(COND_C, "janela_incremental_coluna");
    m.add_a_imm(largura);
    m.rotulo("janela_incremental_coluna");
    m.cp_imm(21);
    m.jp_cond_rotulo(COND_NC, "janela_incremental_laco");
    m.ld_mem_a(VIDEO_COLUNA);
    // linha destino = (vy - Y0) mod altura; fora de 0-18 nao aparece
    m.ld_a_mem(VIDEO_Y0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_Y);
    m.sub_r(REG_B);
    m.cp_imm(altura);
    m.jp_cond_rotulo(COND_C, "janela_incremental_linha");
    m.add_a_imm(altura);
    m.rotulo("janela_incremental_linha");
    m.cp_imm(19);
    m.jp_cond_rotulo(COND_NC, "janela_incremental_laco");
    m.ld_mem_a(VIDEO_LINHA);
    // HL destino = JANELA_BUFFER + linha*32 + coluna
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    for _ in 0..5 {
        m.sla_r(REG_E);
        m.rl_r(REG_D);
    }
    m.ld_hl_imm(JANELA_BUFFER);
    m.add_hl_de();
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.add_hl_de();
    m.push_hl();
    m.call_rotulo("janela_byte");
    m.pop_hl();
    m.ld_r_r(REG_HL, REG_A);
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(JANELA_BUFFER_SUJO);
    m.jp_rotulo("janela_incremental_laco");
    m.rotulo("janela_incremental_pronta");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ret();
    m.rotulo("janela_completa");
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_completa_modo");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(JANELA_BUFFER_SUJO);
    m.rotulo("janela_completa_modo");
    // Banco VRAM pelo modo e banco WRAM da sombra.
    m.ld_a_mem(VIDEO_MODO);
    m.ldh_imm_a(0x4f);
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.ld_r_imm(REG_A, (JANELA_BUFFER >> 8) as u8);
    m.jp_cond_rotulo(COND_Z, "janela_destino_ok");
    m.ld_r_imm(REG_A, (JANELA_ATRIBUTOS >> 8) as u8);
    m.rotulo("janela_destino_ok");
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.rotulo("janela_linha");
    // Y virtual com wrap na altura.
    m.ld_a_mem(VIDEO_Y0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_LINHA);
    m.add_a_r(REG_B);
    m.cp_imm(altura);
    m.jp_cond_rotulo(COND_C, "janela_y_wrap_ok");
    m.sub_imm(altura);
    m.rotulo("janela_y_wrap_ok");
    m.ld_mem_a(VIDEO_Y);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    // Tiles copiam por trechos contiguos da sombra (rapido o bastante
    // para a LCD nao ficar desligada tempo demais); atributos vao tile
    // a tile com cache do par que compartilha o mesmo quadrante.
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_atributos_linha");
    m.rotulo("janela_trecho");
    m.ld_a_mem(VIDEO_COLUNA);
    m.cp_imm(21); // 20 visiveis + 1 da rolagem fina
    m.jp_cond_rotulo(COND_NC, "janela_linha_pronta");
    // X virtual da coluna atual, com wrap na largura.
    m.ld_a_mem(VIDEO_X0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.add_a_r(REG_B);
    m.cp_imm(largura);
    m.jp_cond_rotulo(COND_C, "janela_trecho_x_ok");
    m.sub_imm(largura);
    m.rotulo("janela_trecho_x_ok");
    m.ld_mem_a(VIDEO_X);
    // Tamanho do trecho: ate o fim da linha ou da nametable.
    m.and_imm(0x1f);
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_imm(REG_A, 32);
    m.sub_r(REG_B);
    m.ld_r_r(REG_B, REG_A); // B = tiles ate o fim da nametable
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_imm(REG_A, 21);
    m.sub_r(REG_C); // A = tiles ate o fim da linha copiada
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_C, "janela_trecho_tamanho_ok");
    m.ld_r_r(REG_A, REG_B);
    m.rotulo("janela_trecho_tamanho_ok");
    m.ld_mem_a(VIDEO_RESTO);
    // Fonte: HL = $D000 + fisica*$400 + (Y%30)*32 + (X&31).
    // janela_byte com VIDEO_MODO=0 devolve o tile, mas precisamos do
    // endereco: recalculamos a fisica aqui.
    match config.espelhamento {
        Espelhamento::Horizontal => {
            m.ld_a_mem(VIDEO_Y);
            m.cp_imm(30);
            m.ld_r_imm(REG_A, 0);
            m.jp_cond_rotulo(COND_C, "janela_trecho_fisica");
            m.ld_r_imm(REG_A, 1);
        }
        Espelhamento::Vertical => {
            m.ld_a_mem(VIDEO_X);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::QuatroTelas => {
            m.ld_a_mem(VIDEO_Y);
            m.cp_imm(30);
            m.ld_r_imm(REG_B, 0);
            m.jp_cond_rotulo(COND_C, "janela_trecho_quatro_x");
            m.ld_r_imm(REG_B, 2);
            m.rotulo("janela_trecho_quatro_x");
            m.ld_a_mem(VIDEO_X);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
            m.add_a_r(REG_B);
        }
    }
    m.rotulo("janela_trecho_fisica");
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_L, 0);
    m.ld_a_mem(VIDEO_Y);
    m.cp_imm(30);
    m.jp_cond_rotulo(COND_C, "janela_trecho_y_ok");
    m.sub_imm(30);
    m.rotulo("janela_trecho_y_ok");
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    for _ in 0..5 {
        m.sla_r(REG_E);
        m.rl_r(REG_D);
    }
    m.add_hl_de();
    m.ld_a_mem(VIDEO_X);
    m.and_imm(0x1f);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.add_hl_de();
    // Destino em DE.
    m.ld_a_mem(VIDEO_DESTINO);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.ld_r_r(REG_D, REG_A);
    m.ld_a_mem(VIDEO_RESTO);
    m.ld_r_r(REG_B, REG_A);
    // Copia desenrolada de 8 em 8 com resto.
    m.rotulo("janela_trecho_copia");
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_C, "janela_trecho_resto");
    for _ in 0..8 {
        m.ld_a_hl_mais();
        m.ld_de_a();
        m.inc_de();
    }
    m.ld_r_r(REG_A, REG_B);
    m.sub_imm(8);
    m.ld_r_r(REG_B, REG_A);
    m.jp_rotulo("janela_trecho_copia");
    m.rotulo("janela_trecho_resto");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_trecho_pronto");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_rotulo("janela_trecho_resto");
    m.rotulo("janela_trecho_pronto");
    m.ld_r_r(REG_A, REG_E);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_r(REG_A, REG_D);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.ld_a_mem(VIDEO_COLUNA);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_RESTO);
    m.add_a_r(REG_B);
    m.ld_mem_a(VIDEO_COLUNA);
    m.jp_rotulo("janela_trecho");
    // Atributos: tile a tile no rascunho fixo, reusando o quadrante
    // no X impar, e uma so troca de banco por linha para gravar no
    // buffer de atributos (banco 3). Antes eram duas trocas de
    // banco e recarga do destino a cada tile.
    m.rotulo("janela_atributos_linha");
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.rotulo("janela_coluna_atributo");
    m.ld_a_mem(VIDEO_X0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_COLUNA);
    m.add_a_r(REG_B);
    m.cp_imm(largura);
    m.jp_cond_rotulo(COND_C, "janela_atributo_x_ok");
    m.sub_imm(largura);
    m.rotulo("janela_atributo_x_ok");
    m.ld_mem_a(VIDEO_X);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_atributo_calcula");
    m.ld_a_mem(VIDEO_COLUNA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_atributo_cache");
    m.rotulo("janela_atributo_calcula");
    m.push_de(); // janela_byte destroi DE
    m.call_rotulo("janela_byte");
    m.pop_de();
    m.ld_mem_a(VIDEO_CACHE_ATRIBUTO);
    m.jp_rotulo("janela_atributo_escreve");
    m.rotulo("janela_atributo_cache");
    m.ld_a_mem(VIDEO_CACHE_ATRIBUTO);
    m.rotulo("janela_atributo_escreve");
    m.ld_de_a();
    m.inc_de();
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(21);
    m.jp_cond_rotulo(COND_NZ, "janela_coluna_atributo");
    // Rascunho -> buffer de atributos (banco 3), 21 bytes.
    m.ld_a_mem(VIDEO_DESTINO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_de_imm(FAIXA_ATRIBUTOS_RASCUNHO);
    m.ld_r_imm(REG_A, BANCO_WRAM_ATRIBUTOS);
    m.ldh_imm_a(0x70);
    m.ld_r_imm(REG_B, 21);
    m.rotulo("janela_atributos_copia");
    m.ld_a_de();
    m.inc_de();
    m.ld_hl_mais_a();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_atributos_copia");
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("janela_linha_pronta");
    // Destino anda com stride de 32 (mapa do GBC), embora so 21
    // colunas sejam copiadas: pula as 11 restantes da linha.
    m.ld_a_mem(VIDEO_DESTINO);
    m.add_a_imm(11);
    m.ld_mem_a(VIDEO_DESTINO);
    m.jp_cond_rotulo(COND_NC, "janela_destino_sem_carry");
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.rotulo("janela_destino_sem_carry");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    // 19 linhas bastam: tela de 18 + 1 da rolagem fina.
    m.cp_imm(19);
    m.jp_cond_rotulo(COND_NZ, "janela_linha");
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_completa_fim");
    // Origem nova invalida tambem o buffer de atributos, que foi
    // copiado para a origem anterior: forca o bit2 para o
    // aplicar_video recopiar os atributos logo depois dos tiles,
    // mesmo sem escrita de atributo nova (etapa 15; sem isso a
    // troca de cena/corte mostrava tiles novos com atributos da
    // cena anterior).
    m.ld_a_mem(VIDEO_X0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(JANELA_X0_ANTERIOR);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_origem_nova");
    m.ld_a_mem(VIDEO_Y0);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(JANELA_Y0_ANTERIOR);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_origem_nova");
    m.ld_a_mem(HUD_ATIVO);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(JANELA_HUD_ANTERIOR);
    m.cp_r(REG_B);
    m.jp_cond_rotulo(COND_Z, "janela_origem_mesma");
    m.rotulo("janela_origem_nova");
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.or_imm(0x04);
    m.ld_mem_a(VIDEO_SUJO_ATUAL);
    m.rotulo("janela_origem_mesma");
    m.ld_a_mem(VIDEO_X0);
    m.ld_mem_a(JANELA_X0_ANTERIOR);
    m.ld_a_mem(VIDEO_Y0);
    m.ld_mem_a(JANELA_Y0_ANTERIOR);
    m.ld_a_mem(HUD_ATIVO);
    m.ld_mem_a(JANELA_HUD_ANTERIOR);
    m.xor_r(REG_A);
    m.ld_mem_a(JANELA_SUJOS);
    m.ld_mem_a(JANELA_SUJOS_ESTOURO);
    m.rotulo("janela_completa_fim");
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_completa_fim_modo");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(JANELA_BUFFER_SUJO);
    m.rotulo("janela_completa_fim_modo");
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ret();

    // janela_byte: byte da sombra em (VIDEO_X, VIDEO_Y), tile ou
    // atributo conforme VIDEO_MODO. Banco WRAM de video ja selecionado.
    m.rotulo("janela_byte");
    // Fisica da nametable conforme espelhamento.
    match config.espelhamento {
        Espelhamento::Horizontal => {
            m.ld_a_mem(VIDEO_Y);
            m.cp_imm(30);
            m.ld_r_imm(REG_A, 0);
            m.jp_cond_rotulo(COND_C, "janela_fisica_pronta");
            m.ld_r_imm(REG_A, 1);
        }
        Espelhamento::Vertical => {
            m.ld_a_mem(VIDEO_X);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
        }
        Espelhamento::QuatroTelas => {
            m.ld_a_mem(VIDEO_Y);
            m.cp_imm(30);
            m.ld_r_imm(REG_B, 0);
            m.jp_cond_rotulo(COND_C, "janela_quatro_x");
            m.ld_r_imm(REG_B, 2);
            m.rotulo("janela_quatro_x");
            m.ld_a_mem(VIDEO_X);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.srl_r(REG_A);
            m.and_imm(0x01);
            m.add_a_r(REG_B);
        }
    }
    m.rotulo("janela_fisica_pronta");
    // HL = $D000 + fisica*$400
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_imm(0xd0);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_imm(REG_L, 0);
    // Y dentro da nametable: Y % 30.
    m.ld_a_mem(VIDEO_Y);
    m.cp_imm(30);
    m.jp_cond_rotulo(COND_C, "janela_y_nt_ok");
    m.sub_imm(30);
    m.rotulo("janela_y_nt_ok");
    m.ld_mem_a(VIDEO_TEMP);
    m.ld_a_mem(VIDEO_MODO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "janela_atributo");
    // Tile: HL += (Y%30)*32 + (X&31)
    m.ld_a_mem(VIDEO_TEMP);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    for _ in 0..5 {
        m.sla_r(REG_E);
        m.rl_r(REG_D);
    }
    m.add_hl_de();
    m.ld_a_mem(VIDEO_X);
    m.and_imm(0x1f);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.ret();
    m.rotulo("janela_atributo");
    // Atributo: HL += $3C0 + ((Y%30)/4)*8 + ((X&31)/4)
    m.ld_bc_imm(0x03c0);
    m.add_hl_bc();
    m.ld_a_mem(VIDEO_TEMP);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    for _ in 0..3 {
        m.sla_r(REG_E);
        m.rl_r(REG_D);
    }
    m.add_hl_de();
    m.ld_a_mem(VIDEO_X);
    m.and_imm(0x1f);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    // Quadrante: desloca ((Y&2)<<1) | (X&2) bits.
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_TEMP);
    m.and_imm(0x02);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(VIDEO_X);
    m.and_imm(0x02);
    m.or_r(REG_C);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.rotulo("janela_atributo_desloca");
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.jp_cond_rotulo(COND_Z, "janela_atributo_pronto");
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.dec_r(REG_C);
    m.dec_r(REG_C);
    m.jp_rotulo("janela_atributo_desloca");
    m.rotulo("janela_atributo_pronto");
    m.and_imm(0x03);
    // Banco VRAM do BG pela pattern table (ctrl bit4; com faixa
    // ativa, a travada na decisao, nao a amostrada no split).
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(HUD_ATIVO);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_padrao_sombra");
    m.ld_a_mem(FAIXA_PADRAO);
    m.jp_rotulo("janela_padrao_pronto");
    m.rotulo("janela_padrao_sombra");
    m.ld_a_mem(PPU_CTRL);
    m.and_imm(0x10);
    m.rotulo("janela_padrao_pronto");
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.ret_cond(COND_Z);
    m.or_imm(0x08);
    m.ret();
}

fn montar_joypad(m: &mut Montador) {
    // Amostra o joypad do GBC para o formato NES:
    // bit0 A, 1 B, 2 Select, 3 Start, 4 Cima, 5 Baixo, 6 Esquerda, 7 Direita.
    m.rotulo("amostrar_joypad");
    m.ld_r_imm(REG_A, 0x10); // seleciona botoes (P15 baixo)
    m.ldh_imm_a(0x00);
    m.ldh_a_imm(0x00);
    m.ldh_a_imm(0x00);
    m.cpl();
    m.and_imm(0x0f);
    m.ld_r_r(REG_B, REG_A);
    m.ld_r_imm(REG_A, 0x20); // seleciona direcoes (P14 baixo)
    m.ldh_imm_a(0x00);
    m.ldh_a_imm(0x00);
    m.ldh_a_imm(0x00);
    m.cpl();
    m.and_imm(0x0f); // Direita, Esquerda, Cima, Baixo
    // Reordena para Cima/Baixo/Esquerda/Direita nos bits 4-7.
    m.ld_r_r(REG_C, REG_A);
    m.xor_r(REG_A);
    m.bit_r(2, REG_C);
    m.jp_cond_rotulo(COND_Z, "joy_sem_cima");
    m.or_imm(0x10);
    m.rotulo("joy_sem_cima");
    m.bit_r(3, REG_C);
    m.jp_cond_rotulo(COND_Z, "joy_sem_baixo");
    m.or_imm(0x20);
    m.rotulo("joy_sem_baixo");
    m.bit_r(1, REG_C);
    m.jp_cond_rotulo(COND_Z, "joy_sem_esquerda");
    m.or_imm(0x40);
    m.rotulo("joy_sem_esquerda");
    m.bit_r(0, REG_C);
    m.jp_cond_rotulo(COND_Z, "joy_sem_direita");
    m.or_imm(0x80);
    m.rotulo("joy_sem_direita");
    m.or_r(REG_B);
    m.ld_mem_a(JOYPAD_ESTADO);
    m.ld_r_imm(REG_A, 0x30);
    m.ldh_imm_a(0x00);
    // Com a trava ligada, o registrador acompanha o estado atual.
    m.ld_a_mem(JOYPAD_TRAVA);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.ld_a_mem(JOYPAD_ESTADO);
    m.ld_mem_a(JOYPAD_DESLOCAMENTO);
    m.ret();

    // Leitura $4016: um bit por vez, com $40 no barramento aberto.
    m.rotulo("ler_joypad");
    m.ld_a_mem(JOYPAD_TRAVA);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "ler_joypad_desloca");
    m.ld_a_mem(JOYPAD_ESTADO);
    m.and_imm(0x01);
    m.or_imm(0x40);
    m.ret();
    m.rotulo("ler_joypad_desloca");
    // Preserva BC/DE (etapa 7): shim de cauda.
    m.ld_a_mem(JOYPAD_DESLOCAMENTO);
    m.ldh_imm_a((TEMP2 & 0xff) as u8);
    m.srl_r(REG_A);
    m.or_imm(0x80); // depois dos 8 botoes, le 1
    m.ld_mem_a(JOYPAD_DESLOCAMENTO);
    m.ldh_a_imm((TEMP2 & 0xff) as u8);
    m.and_imm(0x01);
    m.or_imm(0x40);
    m.ret();

    m.rotulo("escrever_joypad");
    m.ld_a_mem(TEMP1);
    m.and_imm(0x01);
    m.ld_mem_a(JOYPAD_TRAVA);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.ld_a_mem(JOYPAD_ESTADO);
    m.ld_mem_a(JOYPAD_DESLOCAMENTO);
    m.ret();

    // APU NES -> GBC: pulso1->CH1, pulso2->CH2, triangulo->CH3
    // (wave RAM triangular), ruido->CH4. DMC e frame counter ($4017)
    // ignorados. Master (NR52/NR50/NR51/NR10/wave) uma vez no boot.
    //
    // Entrada: L = offset de $4000 ja sombreado em REGISTROS_APU,
    // TEMP1 = valor escrito. Destroi A/BC/DE/HL (escrever_memoria
    // preserva tudo para o codigo traduzido).
    //
    // O driver escreve timer-hi ANTES do timer-lo: o trigger sai com
    // o timer-lo velho e a escrita seguinte do timer-lo corrige o
    // periodo sem retrigger (envelope nao reinicia). Por isso o
    // clamp de mudo (pulso t<8, triangulo t<2) so corta na escrita
    // do timer-lo, quando o t final e conhecido: cortar no trigger
    // mataria notas agudas cujo t intermediario (hi novo + lo velho)
    // e <8 mas o t final nao e. Como o driver sempre escreve o lo
    // depois do hi, o estado final e sempre o correto.
    m.rotulo("aplicar_apu");
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0x15);
    m.jp_cond_rotulo(COND_Z, "apu_estado_4015");
    m.cp_imm(0x10);
    m.ret_cond(COND_NC); // DMC/frame counter: ignorar
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0x0c);
    m.ld_r_r(REG_B, REG_A); // B = base do canal (0/4/8/12)
    m.ld_r_r(REG_A, REG_L);
    m.and_imm(0x03);
    m.cp_imm(0x01);
    m.ret_cond(COND_Z); // sweep e registradores inuteis: ignorar
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "apu_ctrl");
    m.cp_imm(0x02);
    m.jp_cond_rotulo(COND_Z, "apu_timer_lo");
    // Registrador 3 do canal: trigger ($4003/$4007/$400B/$400F).

    // Trigger so soa com o canal habilitado no $4015 (no NES o
    // contador de duracao nem carrega com o canal desligado).
    m.ld_r_imm(REG_C, 1);
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_Z, "apu_trigger_mascara_pronta");
    m.rotulo("apu_trigger_mascara");
    m.sla_r(REG_C);
    m.sub_imm(4);
    m.jp_cond_rotulo(COND_NZ, "apu_trigger_mascara");
    m.rotulo("apu_trigger_mascara_pronta");
    m.ld_a_mem(APU_ESTADO);
    m.and_r(REG_C);
    m.jp_cond_rotulo(COND_Z, "apu_gate_off"); // desabilitado: silencio
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_Z, "apu_trigger_triangulo");
    m.cp_imm(12);
    m.jp_cond_rotulo(COND_Z, "apu_trigger_ruido");
    // Pulso: duty e envelope do ctrl sombreado, periodo do timer.
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_r(REG_L, REG_B);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_C, REG_A); // C = ctrl
    m.and_imm(0x1f);
    m.cp_imm(0x10);
    m.jp_cond_rotulo(COND_Z, "apu_gate_off"); // pausa: vol constante 0
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0xc0); // duty copia direta; duracao desligada
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.jp_cond_rotulo(COND_NZ, "apu_nr21");
    m.ldh_imm_a(0x11); // NR11
    m.jp_rotulo("apu_pulso_envelope");
    m.rotulo("apu_nr21");
    m.ldh_imm_a(0x16); // NR21
    m.rotulo("apu_pulso_envelope");
    m.ld_r_r(REG_A, REG_C);
    m.call_rotulo("apu_envelope");
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.jp_cond_rotulo(COND_NZ, "apu_nr22");
    m.ldh_imm_a(0x12); // NR12
    m.jp_rotulo("apu_pulso_periodo");
    m.rotulo("apu_nr22");
    m.ldh_imm_a(0x17); // NR22
    m.rotulo("apu_pulso_periodo");
    m.call_rotulo("apu_ler_timer");
    m.call_rotulo("apu_periodo_x");
    m.ld_r_imm(REG_C, 0x80); // trigger, sem duracao
    m.jp_rotulo("apu_escrever_periodo");

    m.rotulo("apu_trigger_triangulo");
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_imm(REG_L, 8);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_C, REG_A); // C = ctrl ($4008)
    m.and_imm(0x7f);
    m.jp_cond_rotulo(COND_Z, "apu_gate_off"); // R=0: silencio
    m.bit_r(7, REG_C);
    m.jp_cond_rotulo(COND_NZ, "apu_triangulo_sem_limite");
    // Linear counter -> duracao CH3: NR31 = 256 - round(R*256/240)
    // = 256 - R - round(R/15). A = R aqui.
    m.ld_r_imm(REG_D, 0);
    m.add_a_imm(7); // round(R/15) = (R+7)/15
    m.rotulo("apu_triangulo_div15");
    m.cp_imm(15);
    m.jp_cond_rotulo(COND_C, "apu_triangulo_div15_fim");
    m.sub_imm(15);
    m.inc_r(REG_D);
    m.jp_rotulo("apu_triangulo_div15");
    m.rotulo("apu_triangulo_div15_fim");
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x7f);
    m.add_a_r(REG_D);
    m.cpl();
    m.inc_r(REG_A); // A = 256 - (R + round(R/15))
    m.ldh_imm_a(0x1b); // NR31
    m.jp_rotulo("apu_triangulo_nr32");
    m.rotulo("apu_triangulo_sem_limite");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x1b); // NR31 (duracao desligada no NR34)
    m.rotulo("apu_triangulo_nr32");
    m.ld_r_imm(REG_A, 0x20);
    m.ldh_imm_a(0x1c); // NR32: volume 100%
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x1a); // NR30: DAC ligado
    m.push_bc(); // B = base, C = ctrl
    m.call_rotulo("apu_ler_timer");
    m.call_rotulo("apu_periodo_x");
    m.pop_bc();
    m.ld_r_r(REG_A, REG_C);
    m.ld_r_imm(REG_C, 0x80);
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_NZ, "apu_escrever_periodo");
    m.ld_r_imm(REG_C, 0xc0); // trigger + duracao (linear counter)
    m.jp_rotulo("apu_escrever_periodo");

    m.rotulo("apu_trigger_ruido");
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_imm(REG_L, 12);
    m.ld_r_r(REG_A, REG_HL); // ctrl ($400C)
    m.ld_r_r(REG_C, REG_A);
    m.and_imm(0x1f);
    m.cp_imm(0x10);
    m.jp_cond_rotulo(COND_Z, "apu_gate_off"); // pausa
    m.ld_r_r(REG_A, REG_C);
    m.call_rotulo("apu_envelope");
    m.ldh_imm_a(0x21); // NR42
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_imm(REG_L, 14);
    m.ld_r_r(REG_A, REG_HL); // periodo/modo ($400E)
    m.ld_r_r(REG_C, REG_A);
    m.and_imm(0x0f);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.ld_hl_rotulo("apu_ruido_tabela");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.bit_r(7, REG_C);
    m.jp_cond_rotulo(COND_Z, "apu_ruido_nr43");
    m.or_imm(0x08); // modo curto (7 bits)
    m.rotulo("apu_ruido_nr43");
    m.ldh_imm_a(0x22); // NR43
    m.xor_r(REG_A);
    m.ldh_imm_a(0x20); // NR41: duracao desligada
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x23); // NR44: trigger
    m.ret();

    // Ctrl ($4000/$4004/$4008/$400C): so guardar na sombra, exceto
    // pausa, que silencia na hora (o driver corta a nota assim).
    m.rotulo("apu_ctrl");
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_Z, "apu_ctrl_triangulo");
    m.ld_a_mem(TEMP1);
    m.and_imm(0x1f);
    m.cp_imm(0x10); // volume constante 0 = DAC desligado
    m.ret_cond(COND_NZ);
    m.jp_rotulo("apu_gate_off");
    m.rotulo("apu_ctrl_triangulo");
    m.ld_a_mem(TEMP1);
    m.and_imm(0x7f);
    m.ret_cond(COND_NZ); // R>0: so guardar
    m.jp_rotulo("apu_gate_off"); // $4008 com R=0: NR30=0 imediato

    // Timer-lo ($4002/$4006/$400A): atualiza o periodo sem trigger
    // (glissando e correcao do hi-antes-do-lo). $400E (periodo do
    // ruido) so guarda na sombra.
    m.rotulo("apu_timer_lo");
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(12);
    m.ret_cond(COND_Z);
    m.call_rotulo("apu_ler_timer"); // DE = t final
    m.ld_r_r(REG_A, REG_D);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "apu_timer_lo_ok"); // t >= 256
    m.ld_r_imm(REG_C, 8); // pulso mudo com t<8 (hardware NES)
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_NZ, "apu_timer_lo_limite");
    m.ld_r_imm(REG_C, 2); // triangulo mudo com t<2
    m.rotulo("apu_timer_lo_limite");
    m.ld_r_r(REG_A, REG_E);
    m.cp_r(REG_C);
    m.jp_cond_rotulo(COND_C, "apu_gate_off");
    m.rotulo("apu_timer_lo_ok");
    m.call_rotulo("apu_periodo_x"); // DE = x
    m.ld_r_imm(REG_C, 0); // sem trigger, sem duracao (pulso)
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_NZ, "apu_escrever_periodo");
    // Triangulo: preservar o bit de duracao conforme o ctrl.
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_imm(REG_L, 8);
    m.ld_r_r(REG_A, REG_HL);
    m.bit_r(7, REG_A);
    m.jp_cond_rotulo(COND_NZ, "apu_escrever_periodo");
    m.ld_r_imm(REG_C, 0x40);
    m.jp_rotulo("apu_escrever_periodo");

    // $4015: bit do canal 0 desliga o DAC na hora.
    m.rotulo("apu_estado_4015");
    for (bit, base) in [(0u8, 0u8), (1, 4), (2, 8), (3, 12)] {
        let rotulo = format!("apu_estado_4015_canal{bit}");
        m.ld_a_mem(TEMP1);
        m.bit_r(bit, REG_A);
        m.jp_cond_rotulo(COND_NZ, &rotulo);
        m.ld_r_imm(REG_B, base);
        m.call_rotulo("apu_gate_off");
        m.rotulo(&rotulo);
    }
    m.ret();

    // B = base do canal: desliga o DAC (NR12/NR22/NR30/NR42 = 0).
    // Destroi so A.
    m.rotulo("apu_gate_off");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "apu_gate_off_2");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x12);
    m.ret();
    m.rotulo("apu_gate_off_2");
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "apu_gate_off_3");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x17);
    m.ret();
    m.rotulo("apu_gate_off_3");
    m.cp_imm(8);
    m.jp_cond_rotulo(COND_NZ, "apu_gate_off_4");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x1a);
    m.ret();
    m.rotulo("apu_gate_off_4");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x21);
    m.ret();

    // A = ctrl de pulso/ruido -> A = NRx2. Volume constante (bit4):
    // vol<<4 (vol 0 ja foi tratado como pausa). Envelope decay: o
    // NES comeca em 15 e desce a cada (v+1) quartos de quadro
    // (~240 Hz); o GBC desce a cada pace/64 s. pace por v aproxima
    // a duracao total: 0-4->1, 5-8->2, 9-12->3, 13-15->4.
    // Preserva BC/DE/HL.
    m.rotulo("apu_envelope");
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_Z, "apu_envelope_decay");
    m.and_imm(0x0f);
    m.swap_r(REG_A);
    m.ret();
    m.rotulo("apu_envelope_decay");
    m.and_imm(0x0f);
    m.cp_imm(5);
    m.jp_cond_rotulo(COND_C, "apu_envelope_pace1");
    m.cp_imm(9);
    m.jp_cond_rotulo(COND_C, "apu_envelope_pace2");
    m.cp_imm(13);
    m.jp_cond_rotulo(COND_C, "apu_envelope_pace3");
    m.ld_r_imm(REG_A, 0xf4);
    m.ret();
    m.rotulo("apu_envelope_pace1");
    m.ld_r_imm(REG_A, 0xf1);
    m.ret();
    m.rotulo("apu_envelope_pace2");
    m.ld_r_imm(REG_A, 0xf2);
    m.ret();
    m.rotulo("apu_envelope_pace3");
    m.ld_r_imm(REG_A, 0xf3);
    m.ret();

    // B = base -> DE = timer NES de 11 bits das sombras.
    // Destroi A/HL, preserva BC.
    m.rotulo("apu_ler_timer");
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(2);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_E, REG_HL);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.and_imm(0x07);
    m.ld_r_r(REG_D, REG_A);
    m.ret();

    // DE = t (11 bits) -> DE = x do GBC, com
    // x = 2048 - round(1,171742*(t+1)) calculado exato como
    // 2048 - ((75*(t+1)+32)>>6) = 2048 - u - ((11u+32)>>6),
    // u = t+1 (75/64 difere de 1,171742 por <0,25 LSB no pior caso;
    // a forma com 11u nao transborda 16 bits). t>=1747 -> x=0
    // (frequencia abaixo do minimo do GBC). Destroi A/HL.
    m.rotulo("apu_periodo_x");
    m.ld_r_r(REG_A, REG_D);
    m.cp_imm(6); // 1747 = $06D3
    m.jp_cond_rotulo(COND_C, "apu_periodo_x_ok");
    m.jp_cond_rotulo(COND_NZ, "apu_periodo_x_minimo");
    m.ld_r_r(REG_A, REG_E);
    m.cp_imm(0xd3);
    m.jp_cond_rotulo(COND_C, "apu_periodo_x_ok");
    m.rotulo("apu_periodo_x_minimo");
    m.ld_de_imm(0);
    m.ret();
    m.rotulo("apu_periodo_x_ok");
    m.inc_de(); // DE = u = t+1
    m.ld_r_r(REG_H, REG_D);
    m.ld_r_r(REG_L, REG_E);
    m.add_hl_hl();
    m.add_hl_hl();
    m.add_hl_hl(); // HL = 8u
    m.add_hl_de();
    m.add_hl_de();
    m.add_hl_de(); // HL = 11u
    m.ld_r_r(REG_A, REG_L);
    m.add_a_imm(32);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.adc_a_imm(0);
    m.ld_r_r(REG_H, REG_A); // HL = 11u + 32
    for _ in 0..6 {
        m.srl_r(REG_H);
        m.rr_r(REG_L);
    } // HL = (11u+32)>>6
    m.ld_r_r(REG_A, REG_L);
    m.cpl();
    m.add_a_imm(1);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.cpl();
    m.adc_a_imm(0);
    m.add_a_imm(8); // +2048 no byte alto
    m.ld_r_r(REG_H, REG_A); // HL = 2048 - ((11u+32)>>6)
    m.ld_r_r(REG_A, REG_L);
    m.sub_r(REG_E);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.sbc_a_r(REG_D);
    m.ld_r_r(REG_H, REG_A); // HL = x
    m.ld_r_r(REG_D, REG_H);
    m.ld_r_r(REG_E, REG_L);
    m.ret();

    // B = base (0/4/8), DE = x, C = bits altos do NRx4 (trigger
    // $80 e/ou duracao $40): escreve NRx3/NRx4 e retorna.
    m.rotulo("apu_escrever_periodo");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.jp_cond_rotulo(COND_NZ, "apu_periodo_canal2");
    m.ld_r_r(REG_A, REG_E);
    m.ldh_imm_a(0x13); // NR13
    m.ld_r_r(REG_A, REG_D);
    m.or_r(REG_C);
    m.ldh_imm_a(0x14); // NR14
    m.ret();
    m.rotulo("apu_periodo_canal2");
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "apu_periodo_canal3");
    m.ld_r_r(REG_A, REG_E);
    m.ldh_imm_a(0x18); // NR23
    m.ld_r_r(REG_A, REG_D);
    m.or_r(REG_C);
    m.ldh_imm_a(0x19); // NR24
    m.ret();
    m.rotulo("apu_periodo_canal3");
    m.ld_r_r(REG_A, REG_E);
    m.ldh_imm_a(0x1d); // NR33
    m.ld_r_r(REG_A, REG_D);
    m.or_r(REG_C);
    m.ldh_imm_a(0x1e); // NR34
    m.ret();

    // NR43 por indice de periodo do ruido NES (0 = mais agudo).
    m.rotulo("apu_ruido_tabela");
    for valor in [0x00u8, 0x01, 0x02, 0x05, 0x15, 0x17, 0x25, 0x26,
                  0x27, 0x35, 0x37, 0x45, 0x47, 0x55, 0x65, 0x75] {
        m.byte(valor);
    }
}

#[cfg(test)]
mod testes_paleta {
    use super::*;

    // Etapa 15: o refinamento pelo otimo perceptual nao piora
    // nenhum indice no modelo de LCD declarado e melhora os
    // saturados que a inversa com corte errava ($12, $29).
    #[test]
    fn tabela_refinada_nao_piora_e_melhora_saturados() {
        for politica in [perfil::PoliticaPaleta::VivaLcd, perfil::PoliticaPaleta::Fiel] {
            let (tabela, relatorio) = tabela_paleta(politica, false);
            assert!(relatorio.is_none());
            let simples = rede_neural::cor::tabela_deterministica(politica_cor(politica));
            let mut soma_refinada = 0.0;
            let mut soma_simples = 0.0;
            for indice in 0..64u8 {
                let refinado =
                    rede_neural::cor::erro_cor(indice, tabela[indice as usize], politica_cor(politica), 0);
                let simples_erro =
                    rede_neural::cor::erro_cor(indice, simples[indice as usize], politica_cor(politica), 0);
                assert!(
                    refinado <= simples_erro + 1e-9,
                    "indice ${indice:02x} piorou: {refinado} > {simples_erro}"
                );
                soma_refinada += refinado;
                soma_simples += simples_erro;
            }
            assert!(soma_refinada < soma_simples);
        }
        // Legada continua byte a byte a tabela historica.
        let (legada, _) = tabela_paleta(perfil::PoliticaPaleta::Legada, false);
        assert_eq!(
            legada,
            rede_neural::cor::tabela_deterministica(rede_neural::cor::PoliticaCor::Legada)
        );
    }
}
