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

#[derive(Clone, Copy)]
pub struct ConfigRuntime {
    pub vetor_reset: u16,
    pub vetor_nmi: u16,
    pub vetor_irq: u16,
    pub espelhamento: Espelhamento,
    pub tem_chr: bool,
    pub quantidade_instrucoes: u16,
    pub banco_prg0: u8,
    pub banco_prg1: u8,
    pub banco_chr: u8,
    pub banco_tabela: u8,
}

/// Paleta do NES aproximada em RGB555 (64 cores), para BCPS/OCPS.
const PALETA_RGB555: [u16; 64] = [
    0x294a, 0x0011, 0x0215, 0x2016, 0x4013, 0x500c, 0x5005, 0x4200,
    0x2140, 0x00a0, 0x00a0, 0x00a0, 0x0160, 0x0000, 0x0000, 0x0000,
    0x5ad6, 0x035d, 0x04bf, 0x441f, 0x641a, 0x7010, 0x7005, 0x6240,
    0x41a0, 0x01e0, 0x01e0, 0x01c0, 0x02a0, 0x0000, 0x0000, 0x0000,
    0x7fff, 0x2bff, 0x4a7f, 0x6a1f, 0x7c1f, 0x7c17, 0x7c0d, 0x7a40,
    0x5be0, 0x2fe0, 0x1fe0, 0x1fc0, 0x1fe0, 0x0000, 0x0000, 0x0000,
    0x7fff, 0x5bff, 0x6eff, 0x7e5f, 0x7e7f, 0x7e77, 0x7e6d, 0x7e90,
    0x6fe0, 0x4fe0, 0x3fe0, 0x3fc0, 0x3fe0, 0x0000, 0x0000, 0x0000,
];

pub fn montar_runtime(config: ConfigRuntime) -> Result<(Vec<u8>, BTreeMap<String, u16>), String> {
    let mut m = Montador::novo(0x0150);
    montar_inicio(&mut m, config);
    montar_verificar_interrupcao(&mut m, config);
    montar_despachante(&mut m, config);
    montar_pilha_e_flags(&mut m);
    montar_memoria(&mut m, config);
    montar_ppu(&mut m, config);
    montar_video(&mut m, config);
    montar_joypad(&mut m);

    // A tabela do despachante vive em bancos proprios (5 bytes por
    // instrucao: endereco NES, endereco GBC, banco), preenchida pelo
    // layout. Jogos grandes tem milhares de instrucoes; a tabela nao
    // caberia no banco 0 junto do runtime.
    m.rotulo("paleta_rgb555");
    for cor in PALETA_RGB555 {
        m.palavra(cor);
    }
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
    m.ld_mem_a(ESTADO_A);
    m.ld_mem_a(ESTADO_X);
    m.ld_mem_a(ESTADO_Y);
    m.ld_r_imm(REG_A, 0xfd);
    m.ld_mem_a(ESTADO_S);
    m.ld_r_imm(REG_A, 0x24);
    m.ld_mem_a(ESTADO_P);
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
    // LCD ligada, BG com tiles em $8000 e mapa em $9800.
    m.ld_r_imm(REG_A, 0x91);
    m.ldh_imm_a(0x40);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x42);
    m.ldh_imm_a(0x43);
    m.ldh_imm_a(0x0f); // IF = 0
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(0xffff); // IE = VBlank
    m.ei();
    m.ld_hl_imm(config.vetor_reset);
    m.jp_rotulo("despachar");

    // Conversao da CHR ROM: plano 0/plano 1 do NES viram bytes
    // intercalados do GBC. Metade 0 -> VRAM banco 0, metade 1 -> banco 1.
    m.rotulo("converter_chr");
    m.ld_r_imm(REG_A, config.banco_chr);
    m.ld_mem_a(0x2000);
    m.ld_r_imm(REG_B, 0);
    m.ld_de_imm(0x4000);
    m.call_rotulo("converter_metade_chr");
    m.ld_r_imm(REG_B, 1);
    m.ld_de_imm(0x5000);
    m.call_rotulo("converter_metade_chr");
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
    m.ld_a_mem(NMI_PENDENTE);
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    // Contador, nao booleano: VBlanks que passam durante aplicar_video
    // nao coalescem; sao entregues um a um (catch-up), sem perder
    // quadros de logica/musica silenciosamente.
    m.dec_r(REG_A);
    m.ld_mem_a(NMI_PENDENTE);
    m.push_hl();
    m.call_rotulo("aplicar_video");
    m.call_rotulo("amostrar_joypad");
    m.pop_hl();
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(7, REG_A);
    m.ret_cond(COND_Z);
    // Descarta o endereco de retorno nativo: o retorno e pelo RTI.
    m.pop_bc();
    m.ld_r_r(REG_A, REG_H);
    m.call_rotulo("empilhar_a");
    m.ld_r_r(REG_A, REG_L);
    m.call_rotulo("empilhar_a");
    m.ld_a_mem(ESTADO_P);
    m.call_rotulo("empilhar_a");
    m.ld_a_mem(ESTADO_P);
    m.or_imm(0x04); // I = 1
    m.ld_mem_a(ESTADO_P);
    m.ld_hl_imm(config.vetor_nmi);
    m.jp_rotulo("despachar");

    // Vetor de VBlank do GBC aponta para ca (preenchido no layout).
    m.rotulo("rotina_vblank");
    m.push_af();
    m.ld_a_mem(NMI_PENDENTE);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NC, "vblank_contador_cheio");
    m.inc_r(REG_A);
    m.ld_mem_a(NMI_PENDENTE);
    m.rotulo("vblank_contador_cheio");
    m.ld_a_mem(VBLANK_TOTAL);
    m.inc_r(REG_A);
    m.ld_mem_a(VBLANK_TOTAL);
    m.ld_r_imm(REG_A, 0x80);
    m.ld_mem_a(PPU_ESTADO); // vblank setado, sprite 0 limpo
    m.pop_af();
    m.reti();
}

fn montar_despachante(m: &mut Montador, config: ConfigRuntime) {
    // Trampolim entre bancos de codigo: A = banco, HL = destino.
    m.rotulo("trampolim_banco");
    m.ld_mem_a(0x2000);
    m.ld_mem_a(BANCO_CODIGO);
    m.jp_hl();

    // HL = endereco do NES. Busca linear na tabela (5 bytes por entrada:
    // NES u16, GBC u16, banco), que vive em bancos proprios a partir de
    // config.banco_tabela, 3276 entradas por banco. Nao achou = codigo
    // nao descoberto: paramos de forma visivel em vez de executar lixo.
    m.rotulo("despachar");
    m.push_hl();
    m.ld_r_imm(REG_A, (config.quantidade_instrucoes & 0xff) as u8);
    m.ld_mem_a(DESP_RESTANTE);
    m.ld_r_imm(REG_A, (config.quantidade_instrucoes >> 8) as u8);
    m.ld_mem_a(DESP_RESTANTE + 1);
    m.ld_r_imm(REG_A, config.banco_tabela);
    m.ld_mem_a(DESP_BANCO_TABELA);
    m.rotulo("despachar_segmento");
    m.ld_a_mem(DESP_BANCO_TABELA);
    m.ld_mem_a(0x2000);
    // BC = min(restante, 3276)
    m.ld_a_mem(DESP_RESTANTE + 1);
    m.cp_imm(0x0d);
    m.jp_cond_rotulo(COND_NC, "despachar_segmento_cheio");
    m.cp_imm(0x0c);
    m.jp_cond_rotulo(COND_NZ, "despachar_segmento_resto");
    m.ld_a_mem(DESP_RESTANTE);
    m.cp_imm(0xcd);
    m.jp_cond_rotulo(COND_C, "despachar_segmento_resto");
    m.rotulo("despachar_segmento_cheio");
    m.ld_bc_imm(3276);
    m.jp_rotulo("despachar_segmento_pronto");
    m.rotulo("despachar_segmento_resto");
    m.ld_a_mem(DESP_RESTANTE);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(DESP_RESTANTE + 1);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("despachar_segmento_pronto");
    m.ld_r_r(REG_A, REG_C);
    m.ld_mem_a(DESP_SEGMENTO);
    m.ld_r_r(REG_A, REG_B);
    m.ld_mem_a(DESP_SEGMENTO + 1);
    m.pop_hl();
    m.push_hl();
    m.ld_de_imm(0x4000);
    m.rotulo("despachar_laco");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_C);
    m.jp_cond_rotulo(COND_Z, "despachar_proximo_segmento");
    m.ld_a_de();
    m.cp_r(REG_L);
    m.jp_cond_rotulo(COND_NZ, "despachar_pula5");
    m.inc_de();
    m.ld_a_de();
    m.cp_r(REG_H);
    m.jp_cond_rotulo(COND_NZ, "despachar_pula4");
    m.inc_de();
    m.ld_a_de();
    m.ld_r_r(REG_L, REG_A);
    m.inc_de();
    m.ld_a_de();
    m.ld_r_r(REG_H, REG_A);
    m.inc_de();
    m.ld_a_de(); // banco do codigo
    m.ld_mem_a(0x2000);
    m.ld_mem_a(BANCO_CODIGO);
    m.pop_bc(); // descarta o endereco salvo
    m.jp_hl();
    m.rotulo("despachar_pula4");
    m.inc_de();
    m.inc_de();
    m.inc_de();
    m.inc_de();
    m.jp_rotulo("despachar_continua");
    m.rotulo("despachar_pula5");
    m.inc_de();
    m.inc_de();
    m.inc_de();
    m.inc_de();
    m.inc_de();
    m.rotulo("despachar_continua");
    m.dec_bc();
    m.jp_rotulo("despachar_laco");
    m.rotulo("despachar_proximo_segmento");
    // restante -= segmento; se zerou, nao achou.
    m.ld_a_mem(DESP_RESTANTE);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(DESP_RESTANTE + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_a_mem(DESP_SEGMENTO);
    m.ld_r_r(REG_E, REG_A);
    m.ld_a_mem(DESP_SEGMENTO + 1);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.sub_r(REG_E);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.sbc_a_r(REG_D);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(DESP_RESTANTE);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(DESP_RESTANTE + 1);
    m.or_r(REG_L);
    m.jp_cond_rotulo(COND_Z, "despachar_nao_achou");
    m.ld_a_mem(DESP_BANCO_TABELA);
    m.inc_r(REG_A);
    m.ld_mem_a(DESP_BANCO_TABELA);
    m.jp_rotulo("despachar_segmento");
    m.rotulo("despachar_nao_achou");
    m.pop_hl();
    // Espelho de 16K: destino em $8000-$BFFF pode estar traduzido na
    // janela alta $C000-$FFFF (canonizacao da descoberta). Tenta de novo
    // com o bit 14 ligado; se ja estava na janela alta, e armadilha.
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x80);
    m.jp_cond_rotulo(COND_C, "despachar_armadilha");
    m.cp_imm(0xc0);
    m.jp_cond_rotulo(COND_NC, "despachar_armadilha");
    m.ld_r_r(REG_A, REG_H);
    m.or_imm(0x40);
    m.ld_r_r(REG_H, REG_A);
    m.jp_rotulo("despachar");
    m.rotulo("despachar_armadilha");
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(TEMP2);
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(TEMP3);
    m.di();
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
    // PRG ROM: banco 2 ($8000) ou 3 ($C000), janela $4000-$7FFF.
    m.ld_r_imm(REG_B, config.banco_prg0);
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0xc0);
    m.jp_cond_rotulo(COND_C, "ler_rom_banco");
    m.ld_r_imm(REG_B, config.banco_prg1);
    m.rotulo("ler_rom_banco");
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
    m.ret(); // escrita em ROM: mapper 0 nao tem registrador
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
    m.ret();
    m.rotulo("escrever_dma_oam");
    // Copia a pagina TEMP1<<8 para a sombra OAM, byte a byte pelo mapa
    // do NES (funciona para RAM e ROM). O jogo perde ~513 ciclos no
    // hardware; aqui a copia e imediata (sem precisao de ciclos).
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
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x01);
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
    m.ld_a_mem(PPU_ESTADO);
    m.ld_r_r(REG_B, REG_A);
    // Sprite 0 hit aproximado: BG e sprites ligados (os dois, como no
    // hardware), sprite 0 dentro da tela e LY passou do topo dele.
    // Y >= 239 e sprite escondido (o padrao $FF nao pode transbordar
    // para 0 e gerar hit falso). Jogos que esperam o bit exato por
    // scanline precisam de ajuste por jogo (documentado); o laco de
    // espera termina.
    m.ld_a_mem(PPU_MASCARA);
    m.and_imm(0x18);
    m.cp_imm(0x18);
    m.jp_cond_rotulo(COND_NZ, "ler_ppu_estado_fim");
    m.ld_a_mem(OAM_NES);
    m.cp_imm(239);
    m.jp_cond_rotulo(COND_NC, "ler_ppu_estado_fim");
    // Limiar em linhas do GBC: (Y+1) * 144/240 = (Y+1)*3/5. Sem a
    // escala, o hit disparava a ~60% da posicao pretendida.
    m.ld_a_mem(OAM_NES);
    m.inc_r(REG_A);
    m.ld_r_r(REG_C, REG_A);
    m.add_a_r(REG_C);
    m.add_a_r(REG_C); // A = (Y+1)*3 (pode passar de 255: usa carry)
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_imm(REG_D, 0);
    m.jp_cond_rotulo(COND_NC, "sprite0_sem_carry");
    m.ld_r_imm(REG_D, 1);
    m.rotulo("sprite0_sem_carry");
    // Divide DC por 5 subtraindo; quociente em E (maximo 144).
    m.ld_r_imm(REG_E, 0);
    m.rotulo("sprite0_divide");
    m.ld_r_r(REG_A, REG_C);
    m.sub_imm(5);
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.sbc_a_imm(0);
    m.ld_r_r(REG_D, REG_A);
    m.jp_cond_rotulo(COND_C, "sprite0_limiar_pronto");
    m.inc_r(REG_E);
    m.jp_rotulo("sprite0_divide");
    m.rotulo("sprite0_limiar_pronto");
    m.ldh_a_imm(0x44); // LY
    m.cp_r(REG_E);
    m.jp_cond_rotulo(COND_C, "ler_ppu_estado_fim");
    m.cp_imm(144);
    m.jp_cond_rotulo(COND_NC, "ler_ppu_estado_fim");
    // Latch: fica setado ate o inicio do proximo quadro.
    m.ld_a_mem(PPU_ESTADO);
    m.or_imm(0x40);
    m.ld_mem_a(PPU_ESTADO);
    m.ld_r_r(REG_A, REG_B);
    m.or_imm(0x40);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("ler_ppu_estado_fim");
    m.xor_r(REG_A);
    m.ld_mem_a(PPU_ALTERNANCIA);
    m.ld_a_mem(PPU_ESTADO);
    m.and_imm(0x7f);
    m.ld_mem_a(PPU_ESTADO);
    m.ld_r_r(REG_A, REG_B);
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
    m.ld_a_mem(NMI_PENDENTE);
    m.inc_r(REG_A);
    m.ld_mem_a(NMI_PENDENTE);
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
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(PPU_MASCARA);
    m.jp_rotulo("video_sujo_e_volta");
    m.rotulo("escrever_ppu_oam_endereco");
    m.ld_a_mem(TEMP1);
    m.ld_mem_a(OAM_ENDERECO);
    m.ret();
    m.rotulo("escrever_ppu_oam_dados");
    m.ld_a_mem(OAM_ENDERECO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (OAM_NES >> 8) as u8);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.ld_a_mem(OAM_ENDERECO);
    m.inc_r(REG_A);
    m.ld_mem_a(OAM_ENDERECO);
    m.jp_rotulo("video_sujo_e_volta");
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
    m.ld_a_mem(PPU_T);
    m.and_imm(0x1f);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_X_FINO);
    m.or_r(REG_B);
    m.ld_mem_a(ROLAGEM_X);
    // coarse Y: bits5-9
    m.ld_a_mem(PPU_T);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_T + 1);
    m.and_imm(0x03);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.or_r(REG_B);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.add_a_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_T + 1);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.and_imm(0x07);
    m.or_r(REG_B);
    m.ld_mem_a(ROLAGEM_Y);
    // ctrl bits0-1 = t bits10-11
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
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x01);
    m.ld_mem_a(VIDEO_SUJO);
    m.ret();
    m.rotulo("video_rolagem_suja_e_volta");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x02);
    m.ld_mem_a(VIDEO_SUJO);
    m.ret();

    // Escrita de $2007 no endereco VRAM atual, com incremento.
    m.rotulo("escrever_ppu_dados");
    m.call_rotulo("carregar_endereco_ppu");
    m.ld_r_r(REG_A, REG_H);
    m.cp_imm(0x20);
    m.jp_cond_rotulo(COND_C, "escrever_dados_chr");
    m.cp_imm(0x3f);
    m.jp_cond_rotulo(COND_NC, "escrever_dados_paleta");
    m.call_rotulo("endereco_sombra_nametable");
    m.ld_a_mem(TEMP1);
    m.ld_de_a();
    m.ld_r_imm(REG_A, 1);
    m.ldh_imm_a(0x70);
    m.jp_rotulo("escrever_dados_fim");
    m.rotulo("escrever_dados_chr");
    if config.tem_chr {
        // CHR ROM: escrita na pattern table e ignorada no hardware.
        m.jp_rotulo("escrever_dados_fim");
    }
    m.call_rotulo("destino_chr_vram");
    m.ld_a_mem(TEMP1);
    m.ld_de_a();
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.jp_rotulo("escrever_dados_fim");
    m.rotulo("escrever_dados_paleta");
    m.call_rotulo("indice_paleta");
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, (PALETA >> 8) as u8);
    m.ld_a_mem(TEMP1);
    m.ld_r_r(REG_HL, REG_A);
    m.rotulo("escrever_dados_fim");
    m.ld_a_mem(VIDEO_SUJO);
    m.or_imm(0x01);
    m.ld_mem_a(VIDEO_SUJO);
    m.jp_rotulo("incrementar_endereco_ppu");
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
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.ld_mem_a(VIDEO_SUJO_ATUAL);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_SUJO);
    // LCDC: ligado, tiles $8000, mapa $9800, BG sempre ligado no GBC
    // (BG desligado no NES vira cor de fundo via paleta, nao branco);
    // sprites pela mascara; sprite 8x16 pelo ctrl bit5.
    m.ld_r_imm(REG_B, 0x91);
    m.ld_a_mem(PPU_MASCARA);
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
    m.ld_a_mem(VIDEO_SUJO_ATUAL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_NZ, "video_completo");
    m.call_rotulo("origem_mudou");
    m.or_r(REG_A);
    m.ret_cond(COND_Z);
    m.rotulo("video_completo");
    // Registra a rolagem total desta copia: e a base do split de meio
    // de quadro (HUD fixo + area rolando, via sprite 0 ou temporizacao).
    m.ld_a_mem(ROLAGEM_X);
    m.ld_mem_a(ROLAGEM_BASE_X);
    m.xor_r(REG_A);
    m.ld_mem_a(ROLAGEM_BASE_X + 1);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "video_base_x_pronta");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(ROLAGEM_BASE_X + 1);
    m.rotulo("video_base_x_pronta");
    m.ld_a_mem(ROLAGEM_Y);
    m.cp_imm(240);
    m.jp_cond_rotulo(COND_C, "video_base_y_ok");
    m.xor_r(REG_A);
    m.rotulo("video_base_y_ok");
    m.ld_mem_a(ROLAGEM_BASE_Y);
    m.xor_r(REG_A);
    m.ld_mem_a(ROLAGEM_BASE_Y + 1);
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
    m.rotulo("video_base_y_pronta");
    m.call_rotulo("aplicar_paletas");
    m.call_rotulo("aplicar_oam");
    // Janela: prepara no buffer WRAM durante o quadro visivel e
    // transfere por GDMA no VBlank seguinte. Escrita direta em VRAM
    // durante o desenho e ignorada no hardware; desligar a LCD
    // deixava a tela branca; HDMA HBlank com espera travava o jogo.
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_MODO);
    m.call_rotulo("copiar_janela");
    m.call_rotulo("esperar_proximo_vblank");
    m.xor_r(REG_A);
    m.call_rotulo("transferir_janela_gdma");
    m.ld_r_imm(REG_A, 1);
    m.ld_mem_a(VIDEO_MODO);
    m.call_rotulo("copiar_janela");
    m.call_rotulo("esperar_proximo_vblank");
    m.ld_r_imm(REG_A, 1);
    m.call_rotulo("transferir_janela_gdma");
    m.xor_r(REG_A);
    m.ldh_imm_a(0x4f);
    m.ret();

    // Espera o contador de VBlank avancar (HALT, sem busy-wait).
    m.rotulo("esperar_proximo_vblank");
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
    m.ld_r_imm(REG_A, (JANELA_BUFFER >> 8) as u8);
    m.ldh_imm_a(0x51);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x52);
    m.ld_r_imm(REG_A, 0x18);
    m.ldh_imm_a(0x53);
    m.xor_r(REG_A);
    m.ldh_imm_a(0x54);
    m.ld_r_imm(REG_A, 63); // GDMA, 64 blocos de 16 bytes
    m.ldh_imm_a(0x55);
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
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "origem_x_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(32);
    m.ld_r_r(REG_B, REG_A);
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
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "origem_y_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(30);
    m.ld_r_r(REG_B, REG_A);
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
    m.rotulo("aplicar_rolagem_imediata");
    m.ldh_a_imm(0x44); // LY
    m.cp_imm(144);
    m.ret_cond(COND_NC);
    // SCX = ROLAGEM_X - BASE_X + (BASE_X & 7)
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
    // SCY = Y_efetivo + (ctrl bit1 ? 240 : 0) - BASE_Y + (BASE_Y & 7)
    m.ld_a_mem(ROLAGEM_BASE_Y);
    m.and_imm(0x07);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(ROLAGEM_Y);
    m.cp_imm(240);
    m.jp_cond_rotulo(COND_C, "split_y_ok");
    m.xor_r(REG_A);
    m.rotulo("split_y_ok");
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "split_y_sem_nt");
    m.ld_r_r(REG_A, REG_C);
    m.add_a_imm(240);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("split_y_sem_nt");
    m.ld_a_mem(ROLAGEM_BASE_Y);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.sub_r(REG_D);
    m.add_a_r(REG_B);
    m.ldh_imm_a(0x42);
    m.ret();

    // Paletas: 4 de fundo (BCPS) e 4 de sprite (OCPS), cor 0 sempre a
    // cor de fundo universal PALETA[0].
    m.rotulo("aplicar_paletas");
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x68);
    m.ld_hl_imm(PALETA);
    m.call_rotulo("aplicar_grupo_paleta");
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x6a);
    m.ld_hl_imm(PALETA + 16);
    m.jp_rotulo("aplicar_grupo_paleta");
    // HL = sombra das 4 paletas; destino ja selecionado em BCPS/OCPS.
    // Distingue fundo/sprite pelo endereco alto guardado em TEMP2.
    m.rotulo("aplicar_grupo_paleta");
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(TEMP2);
    m.ld_r_imm(REG_B, 4);
    m.rotulo("paleta_grupo");
    m.ld_r_imm(REG_C, 4);
    m.rotulo("paleta_cor");
    // BG desligado no NES mostra a cor universal; no GBC mantemos o BG
    // ligado e forcamos a paleta de fundo para o backdrop (nada de
    // tela branca). Grupo de fundo tem TEMP2 = byte baixo de PALETA.
    m.ld_a_mem(TEMP2);
    m.cp_imm((PALETA & 0xff) as u8);
    m.jp_cond_rotulo(COND_NZ, "paleta_cor_sem_backdrop");
    m.ld_a_mem(PPU_MASCARA);
    m.bit_r(3, REG_A);
    m.jp_cond_rotulo(COND_NZ, "paleta_cor_sem_backdrop");
    m.ld_a_mem(PALETA);
    m.jp_rotulo("paleta_cor_pronta");
    m.rotulo("paleta_cor_sem_backdrop");
    m.ld_r_r(REG_A, REG_C);
    m.cp_imm(4);
    m.jp_cond_rotulo(COND_NZ, "paleta_cor_normal");
    m.ld_a_mem(PALETA); // cor 0 universal
    m.jp_rotulo("paleta_cor_pronta");
    m.rotulo("paleta_cor_normal");
    m.ld_r_r(REG_A, REG_HL);
    m.rotulo("paleta_cor_pronta");
    m.inc_hl();
    m.and_imm(0x3f);
    // Busca RGB555 na tabela: DE = paleta_rgb555 + indice*2.
    m.push_bc();
    m.push_hl();
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_imm(REG_H, 0);
    m.add_hl_hl();
    m.ld_de_rotulo("paleta_rgb555");
    m.add_hl_de();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_E, REG_A);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_D, REG_A);
    m.pop_hl();
    m.pop_bc();
    // Escreve baixo/alto em BCPD ($FF69) ou OCPD ($FF6B).
    m.ld_a_mem(TEMP2);
    m.cp_imm((PALETA & 0xff) as u8);
    m.ld_r_r(REG_A, REG_E);
    m.jp_cond_rotulo(COND_NZ, "paleta_sprite_baixo");
    m.ldh_imm_a(0x69);
    m.ld_r_r(REG_A, REG_D);
    m.ldh_imm_a(0x69);
    m.jp_rotulo("paleta_proxima");
    m.rotulo("paleta_sprite_baixo");
    m.ldh_imm_a(0x6b);
    m.ld_r_r(REG_A, REG_D);
    m.ldh_imm_a(0x6b);
    m.rotulo("paleta_proxima");
    m.dec_r(REG_C);
    m.jp_cond_rotulo(COND_NZ, "paleta_cor");
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "paleta_grupo");
    m.ret();

    // OAM: 40 sprites convertidos; os 24 restantes do NES sao cortados
    // (politica documentada: primeiros 40 na ordem da OAM).
    m.rotulo("aplicar_oam");
    m.ld_hl_imm(OAM_NES);
    m.ld_de_imm(OAM_BUFFER_GBC);
    m.ld_r_imm(REG_B, 40);
    m.rotulo("oam_sprite");
    m.ld_r_r(REG_A, REG_HL); // Y do NES
    m.inc_hl();
    m.cp_imm(0xf0);
    m.jp_cond_rotulo(COND_NC, "oam_escondido");
    m.add_a_imm(17); // Y do NES e topo-1; GBC e topo+16
    m.ld_mem_a(VIDEO_TEMP);
    m.ld_r_r(REG_A, REG_HL); // tile
    m.inc_hl();
    m.ld_mem_a(VIDEO_TEMP2);
    m.ld_r_r(REG_A, REG_HL); // atributos NES
    m.inc_hl();
    m.ld_r_r(REG_C, REG_A);
    m.ld_r_r(REG_A, REG_HL); // X
    m.inc_hl();
    m.add_a_imm(8);
    m.jp_cond_rotulo(COND_NC, "oam_x_ok");
    m.xor_r(REG_A); // X>=248: fora pela direita, nao reaparece a esquerda
    m.rotulo("oam_x_ok");
    m.push_af();
    // Monta atributo GBC a partir de C.
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x03);
    m.ld_r_r(REG_C, REG_A);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(3, REG_A); // pattern table dos sprites -> banco VRAM
    m.jp_cond_rotulo(COND_Z, "oam_sem_banco");
    m.ld_r_r(REG_A, REG_C);
    m.or_imm(0x08);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("oam_sem_banco");
    m.push_hl();
    m.ld_hl_imm(OAM_NES);
    m.pop_hl();
    // Recupera atributos originais do byte ja avancado: reler de HL-2.
    m.dec_hl();
    m.dec_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.inc_hl();
    m.inc_hl();
    m.bit_r(6, REG_A); // flip X NES -> GBC bit5
    m.jp_cond_rotulo(COND_Z, "oam_sem_flipx");
    m.push_af();
    m.ld_r_r(REG_A, REG_C);
    m.or_imm(0x20);
    m.ld_r_r(REG_C, REG_A);
    m.pop_af();
    m.rotulo("oam_sem_flipx");
    m.bit_r(7, REG_A); // flip Y -> bit6
    m.jp_cond_rotulo(COND_Z, "oam_sem_flipy");
    m.push_af();
    m.ld_r_r(REG_A, REG_C);
    m.or_imm(0x40);
    m.ld_r_r(REG_C, REG_A);
    m.pop_af();
    m.rotulo("oam_sem_flipy");
    m.bit_r(5, REG_A); // atras do fundo -> prioridade bit7
    m.jp_cond_rotulo(COND_Z, "oam_sem_prioridade");
    m.ld_r_r(REG_A, REG_C);
    m.or_imm(0x80);
    m.ld_r_r(REG_C, REG_A);
    m.rotulo("oam_sem_prioridade");
    m.ld_a_mem(VIDEO_TEMP);
    m.ld_de_a();
    m.inc_de();
    m.pop_af(); // X+8
    m.ld_de_a();
    m.inc_de();
    m.ld_a_mem(VIDEO_TEMP2);
    m.ld_de_a();
    m.inc_de();
    m.ld_r_r(REG_A, REG_C);
    m.ld_de_a();
    m.inc_de();
    m.jp_rotulo("oam_proximo");
    m.rotulo("oam_escondido");
    m.inc_hl();
    m.inc_hl();
    m.inc_hl();
    m.xor_r(REG_A);
    m.ld_de_a();
    m.inc_de();
    m.ld_de_a();
    m.inc_de();
    m.ld_de_a();
    m.inc_de();
    m.ld_de_a();
    m.inc_de();
    m.rotulo("oam_proximo");
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "oam_sprite");
    // DMA FF46 do buffer convertido para a OAM (nunca byte a byte em
    // FE00 durante o desenho).
    m.ld_r_imm(REG_A, (OAM_BUFFER_GBC >> 8) as u8);
    m.ldh_imm_a(0x46);
    m.ret();

    montar_copiar_janela(m, config);
}

fn montar_copiar_janela(m: &mut Montador, config: ConfigRuntime) {
    let (largura, altura): (u8, u8) = match config.espelhamento {
        Espelhamento::Horizontal => (32, 60),
        Espelhamento::Vertical => (64, 30),
        Espelhamento::QuatroTelas => (64, 60),
    };
    // Copia 32x32 tiles (ou atributos, VIDEO_MODO=1) da janela virtual
    // que comeca no tile da rolagem para o mapa $9800 do GBC.
    m.rotulo("copiar_janela");
    // Tile inicial X: (ctrl bit0 ? 32 : 0) + ROLAGEM_X/8.
    m.ld_a_mem(ROLAGEM_X);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.srl_r(REG_A);
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(0, REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_x_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(32);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("janela_x_pronto");
    m.ld_r_r(REG_A, REG_B);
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
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(1, REG_A);
    m.jp_cond_rotulo(COND_Z, "janela_y_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(30);
    m.ld_r_r(REG_B, REG_A);
    m.rotulo("janela_y_pronto");
    m.ld_r_r(REG_A, REG_B);
    m.cp_imm(altura);
    m.jp_cond_rotulo(COND_C, "janela_y0_ok");
    m.sub_imm(altura);
    m.rotulo("janela_y0_ok");
    m.ld_mem_a(VIDEO_Y0);
    // Banco VRAM pelo modo e banco WRAM da sombra.
    m.ld_a_mem(VIDEO_MODO);
    m.ldh_imm_a(0x4f);
    m.ld_r_imm(REG_A, BANCO_WRAM_VIDEO);
    m.ldh_imm_a(0x70);
    m.xor_r(REG_A);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_imm(REG_A, (JANELA_BUFFER >> 8) as u8);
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
    m.jp_cond_rotulo(COND_NZ, "janela_coluna_atributo");
    m.rotulo("janela_trecho");
    m.ld_a_mem(VIDEO_COLUNA);
    m.cp_imm(32);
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
    m.ld_r_imm(REG_A, 32);
    m.sub_r(REG_C); // A = tiles ate o fim da linha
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
    m.rotulo("janela_trecho_copia");
    m.ld_a_hl_mais();
    m.ld_de_a();
    m.inc_de();
    m.dec_r(REG_B);
    m.jp_cond_rotulo(COND_NZ, "janela_trecho_copia");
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
    // Atributos: tile a tile, reusando o quadrante no X impar.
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
    m.call_rotulo("janela_byte");
    m.ld_mem_a(VIDEO_CACHE_ATRIBUTO);
    m.jp_rotulo("janela_atributo_escreve");
    m.rotulo("janela_atributo_cache");
    m.ld_a_mem(VIDEO_CACHE_ATRIBUTO);
    m.rotulo("janela_atributo_escreve");
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(VIDEO_DESTINO);
    m.ld_r_r(REG_L, REG_A);
    m.ld_a_mem(VIDEO_DESTINO + 1);
    m.ld_r_r(REG_H, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.ld_hl_mais_a();
    m.ld_r_r(REG_A, REG_L);
    m.ld_mem_a(VIDEO_DESTINO);
    m.ld_r_r(REG_A, REG_H);
    m.ld_mem_a(VIDEO_DESTINO + 1);
    m.ld_a_mem(VIDEO_COLUNA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_COLUNA);
    m.cp_imm(32);
    m.jp_cond_rotulo(COND_NZ, "janela_coluna_atributo");
    m.rotulo("janela_linha_pronta");
    m.ld_a_mem(VIDEO_LINHA);
    m.inc_r(REG_A);
    m.ld_mem_a(VIDEO_LINHA);
    m.cp_imm(32);
    m.jp_cond_rotulo(COND_NZ, "janela_linha");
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
    // Banco VRAM do BG pela pattern table (ctrl bit4).
    m.ld_r_r(REG_B, REG_A);
    m.ld_a_mem(PPU_CTRL);
    m.bit_r(4, REG_A);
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
    m.ld_a_mem(JOYPAD_DESLOCAMENTO);
    m.ld_r_r(REG_B, REG_A);
    m.srl_r(REG_A);
    m.or_imm(0x80); // depois dos 8 botoes, le 1
    m.ld_mem_a(JOYPAD_DESLOCAMENTO);
    m.ld_r_r(REG_A, REG_B);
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

    // APU: canais de pulso 1/2 mapeados para CH1/CH2 do GBC de forma
    // aproximada (duty, volume constante, periodo). Triangulo, ruido e
    // DPCM ainda nao tem som; os registradores ficam sombreados.
    // Entrada: L = registrador $4000+L ja sombreado, TEMP1 = valor.
    m.rotulo("aplicar_apu");
    m.ld_r_r(REG_A, REG_L);
    m.cp_imm(0x03);
    m.jp_cond_rotulo(COND_Z, "apu_pulso1");
    m.cp_imm(0x07);
    m.jp_cond_rotulo(COND_Z, "apu_pulso2");
    m.ret();
    m.rotulo("apu_pulso1");
    m.ld_r_imm(REG_B, 0x00);
    m.jp_rotulo("apu_pulso");
    m.rotulo("apu_pulso2");
    m.ld_r_imm(REG_B, 0x04);
    m.rotulo("apu_pulso");
    // Liga o som e os canais.
    m.ld_r_imm(REG_A, 0x80);
    m.ldh_imm_a(0x26);
    m.ld_r_imm(REG_A, 0x77);
    m.ldh_imm_a(0x24);
    m.ld_r_imm(REG_A, 0x33);
    m.ldh_imm_a(0x25);
    // Registradores sombra do canal: base = REGISTROS_APU + B.
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_r(REG_L, REG_B);
    m.ld_r_r(REG_A, REG_HL); // duty/volume
    m.ld_r_r(REG_C, REG_A);
    // NRx1: duty nos bits 7-6.
    m.and_imm(0xc0);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.jp_cond_rotulo(COND_NZ, "apu_nr21");
    m.ldh_imm_a(0x11);
    m.jp_rotulo("apu_envelope");
    m.rotulo("apu_nr21");
    m.ldh_imm_a(0x16);
    m.rotulo("apu_envelope");
    // NRx2: volume constante (bit4) ou envelope; aproximamos pelo
    // volume inicial nos bits 7-4 e decaimento se nao for constante.
    m.ld_r_r(REG_A, REG_C);
    m.and_imm(0x0f);
    m.swap_r(REG_A);
    m.ld_r_r(REG_D, REG_A);
    m.ld_r_r(REG_A, REG_C);
    m.bit_r(4, REG_A);
    m.jp_cond_rotulo(COND_NZ, "apu_volume_constante");
    m.ld_r_r(REG_A, REG_D);
    m.or_imm(0x03);
    m.ld_r_r(REG_D, REG_A);
    m.rotulo("apu_volume_constante");
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_D);
    m.jp_cond_rotulo(COND_NZ, "apu_nr22");
    m.ldh_imm_a(0x12);
    m.jp_rotulo("apu_periodo");
    m.rotulo("apu_nr22");
    m.ldh_imm_a(0x17);
    m.rotulo("apu_periodo");
    // Periodo NES de 11 bits em HL (sombra +2/+3).
    m.ld_r_imm(REG_H, (REGISTROS_APU >> 8) as u8);
    m.ld_r_r(REG_A, REG_B);
    m.add_a_imm(2);
    m.ld_r_r(REG_L, REG_A);
    m.ld_r_r(REG_A, REG_HL);
    m.ld_r_r(REG_E, REG_A);
    m.inc_hl();
    m.ld_r_r(REG_A, REG_HL);
    m.and_imm(0x07);
    m.ld_r_r(REG_D, REG_A);
    // Frequencia GBC aproximada: reg = 2048 - (t+1)*75/64.
    // DE = t+1; HL = DE + DE*11/64, calculado por deslocamentos.
    m.inc_de();
    m.ld_r_r(REG_H, REG_D);
    m.ld_r_r(REG_L, REG_E);
    // HL = DE/64 * 11 aproximado por (DE>>3)+(DE>>5)+(DE>>6) ~ 11/64.
    m.push_de();
    m.srl_r(REG_D);
    m.rr_r(REG_E);
    m.srl_r(REG_D);
    m.rr_r(REG_E);
    m.srl_r(REG_D);
    m.rr_r(REG_E);
    m.add_hl_de();
    m.srl_r(REG_D);
    m.rr_r(REG_E);
    m.srl_r(REG_D);
    m.rr_r(REG_E);
    m.add_hl_de();
    m.srl_r(REG_D);
    m.rr_r(REG_E);
    m.add_hl_de();
    m.pop_de();
    // HL = 2048 - HL
    m.ld_r_r(REG_A, REG_L);
    m.cpl();
    m.add_a_imm(1);
    m.ld_r_r(REG_E, REG_A);
    m.ld_r_r(REG_A, REG_H);
    m.cpl();
    m.adc_a_imm(0);
    m.and_imm(0x07);
    m.ld_r_r(REG_D, REG_A);
    // NRx3 = byte baixo, NRx4 = trigger + byte alto.
    m.ld_r_r(REG_A, REG_B);
    m.or_r(REG_A);
    m.ld_r_r(REG_A, REG_E);
    m.jp_cond_rotulo(COND_NZ, "apu_nr23");
    m.ldh_imm_a(0x13);
    m.ld_r_r(REG_A, REG_D);
    m.or_imm(0x80);
    m.ldh_imm_a(0x14);
    m.ret();
    m.rotulo("apu_nr23");
    m.ldh_imm_a(0x18);
    m.ld_r_r(REG_A, REG_D);
    m.or_imm(0x80);
    m.ldh_imm_a(0x19);
    m.ret();
}
