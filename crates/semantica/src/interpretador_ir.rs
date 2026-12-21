// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

//! Interpretador da IR semântica.
//!
//! A semântica de CPU é implementada **neste módulo**, separada da CPU do
//! oráculo: registradores, flags, pilha e controle de fluxo são próprios.
//! Do oráculo só se usa o barramento/dispositivos como modelo de hardware
//! (`ler_barramento`/`escrever_barramento`, relógio via `avancar_ciclos`,
//! linhas de interrupção, DMA pendente e o fechamento do quadro). É essa
//! separação que torna o diferencial IR × oráculo significativo para a
//! elevação e para a CPU; o modelo de dispositivos é compartilhado.
//!
//! Modelo de tempo (o mesmo documentado no oráculo): o relógio avança os
//! ciclos base da instrução, os efeitos no barramento acontecem, e os
//! extras (página + desvio + DMA) avançam no fim. É essa ordem de fase que
//! destrava o polling `LDA $2002 / BPL` com NMI ligado e alinha a fronteira
//! de quadro entre IR e oráculo.
//! Interrupções são amostradas entre nós: NMI pendente (ou IRQ com I=0) é
//! atendido antes do próximo nó, custando 7 ciclos. RMW em memória faz uma
//! única escrita, sem a escrita fictícia do valor original.

use crate::ir_semantica::{
    AlvoDeslocamento, Condicao, Destino, Fonte, NoSemantico, Operacao, ProgramaElevado,
    Registrador,
};
use crate::oraculo::Oraculo;
use crate::QuadroReferencia;

// Bits do registrador de status (P). B e U só existem na cópia empilhada:
// internamente U fica sempre definido e B sempre limpo.
const CARRY: u8 = 0x01;
const ZERO: u8 = 0x02;
const INIBIR_IRQ: u8 = 0x04;
const DECIMAL: u8 = 0x08;
const QUEBRA: u8 = 0x10;
const NAO_USADO: u8 = 0x20;
const ESTOURO: u8 = 0x40;
const NEGATIVO: u8 = 0x80;

/// Trava de segurança por quadro: um quadro de NTSC tem ~29,8 mil ciclos e
/// nenhuma instrução custa menos de 2, então passar de alguns milhões de nós
/// significa relógio que não avança — erro declarado, não laço infinito.
const MAXIMO_NOS_POR_QUADRO: u64 = 4_000_000;

pub struct MaquinaIr {
    oraculo: Oraculo,
    programa: ProgramaElevado,
    a: u8,
    x: u8,
    y: u8,
    sp: u8,
    p: u8,
    /// PC como a CPU o vê (pode estar na janela espelhada $8000-$BFFF do
    /// NROM-16K); a consulta ao programa canoniza.
    pc: u16,
}

impl MaquinaIr {
    /// Cria a máquina no estado de reset: SP=$FD, I definido, PC do vetor
    /// $FFFC, A=X=Y=0.
    pub fn novo(rom: &ines::Rom, programa: ProgramaElevado) -> Result<MaquinaIr, String> {
        let oraculo = Oraculo::novo(rom)?;
        let pc = oraculo.vetor(0xfffc);
        Ok(MaquinaIr {
            oraculo,
            programa,
            a: 0,
            x: 0,
            y: 0,
            sp: 0xfd,
            p: NAO_USADO | INIBIR_IRQ,
            pc,
        })
    }

    pub fn definir_botoes(&mut self, botoes: u8) {
        self.oraculo.definir_botoes(botoes);
    }

    pub fn programa(&self) -> &ProgramaElevado {
        &self.programa
    }

    pub fn pc(&self) -> u16 {
        self.pc
    }

    /// (A, X, Y, SP, P) atuais, para diagnóstico.
    pub fn registradores(&self) -> (u8, u8, u8, u8, u8) {
        (self.a, self.x, self.y, self.sp, self.p)
    }

    /// Executa até a próxima fronteira de quadro do barramento e fecha a
    /// referência com o estado desta CPU.
    ///
    /// Erro claro se o PC cair num endereço não elevado: isso é achado de
    /// cobertura (trace incompleto ou salto dinâmico não observado), nunca
    /// algo para contornar em silêncio.
    pub fn executar_quadro(&mut self) -> Result<QuadroReferencia, String> {
        let alvo = self.oraculo.quadros_completos() + 1;
        let mut ciclos_no_quadro: u64 = 0;
        let mut nos_executados: u64 = 0;
        while self.oraculo.quadros_completos() < alvo {
            ciclos_no_quadro += self.atender_interrupcao() as u64;
            if self.oraculo.quadros_completos() >= alvo {
                break;
            }
            // Identidade por banco (etapa 8): o banco fisico vem do
            // estado do mapper no barramento compartilhado.
            let banco = self.oraculo.banco_prg_em(self.pc).unwrap_or(0);
            let no = *self.programa.no_em_banco(banco, self.pc).ok_or_else(|| {
                format!(
                    "PC caiu em {banco}:${:04X}, endereco nao elevado na IR \
                     (cobertura incompleta: trace nao observou este caminho \
                     ou salto dinamico nao resolvido)",
                    self.pc
                )
            })?;
            ciclos_no_quadro += self.executar_no(&no) as u64;
            nos_executados += 1;
            if nos_executados > MAXIMO_NOS_POR_QUADRO {
                return Err(format!(
                    "quadro nao fechou apos {MAXIMO_NOS_POR_QUADRO} nos executados \
                     (PC em ${:04X}); o relogio do barramento nao esta avancando",
                    self.pc
                ));
            }
        }
        Ok(self.oraculo.fechar_quadro(
            self.pc,
            self.a,
            self.x,
            self.y,
            self.sp,
            self.p,
            ciclos_no_quadro,
        ))
    }

    /// Executa `quantidade` quadros; `roteiro` recebe o número absoluto do
    /// quadro (o mesmo que [`crate::roteiro_botoes`] espera) e devolve os
    /// botões dele.
    pub fn executar_quadros(
        &mut self,
        quantidade: u64,
        roteiro: impl Fn(u64) -> u8,
    ) -> Result<Vec<QuadroReferencia>, String> {
        let mut quadros = Vec::with_capacity(quantidade as usize);
        for _ in 0..quantidade {
            self.definir_botoes(roteiro(self.oraculo.quadros_completos()));
            quadros.push(self.executar_quadro()?);
        }
        Ok(quadros)
    }

    // -- interrupções -----------------------------------------------------

    /// Atende NMI/IRQ pendente entre nós. Devolve os ciclos gastos (0 ou 7),
    /// já avançados no relógio do barramento.
    fn atender_interrupcao(&mut self) -> u32 {
        let vetor = if self.oraculo.tomar_nmi() {
            0xfffa
        } else if self.p & INIBIR_IRQ == 0 && self.oraculo.irq_pendente() {
            0xfffe
        } else {
            return 0;
        };
        self.empilhar_u16(self.pc);
        self.empilhar((self.p & !QUEBRA) | NAO_USADO);
        self.p |= INIBIR_IRQ;
        self.pc = self.oraculo.vetor(vetor);
        self.oraculo.avancar_ciclos(7);
        7
    }

    // -- pilha ------------------------------------------------------------

    fn empilhar(&mut self, valor: u8) {
        self.oraculo
            .escrever_barramento(0x0100 | self.sp as u16, valor);
        self.sp = self.sp.wrapping_sub(1);
    }

    fn empilhar_u16(&mut self, valor: u16) {
        self.empilhar((valor >> 8) as u8);
        self.empilhar(valor as u8);
    }

    fn desempilhar(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        self.oraculo.ler_barramento(0x0100 | self.sp as u16)
    }

    fn desempilhar_u16(&mut self) -> u16 {
        let baixo = self.desempilhar() as u16;
        let alto = self.desempilhar() as u16;
        (alto << 8) | baixo
    }

    // -- flags ------------------------------------------------------------

    fn definir_flag(&mut self, flag: u8, definida: bool) {
        if definida {
            self.p |= flag;
        } else {
            self.p &= !flag;
        }
    }

    fn flags_nz(&mut self, valor: u8) {
        self.definir_flag(ZERO, valor == 0);
        self.definir_flag(NEGATIVO, valor & 0x80 != 0);
    }

    fn registrador(&self, registrador: Registrador) -> u8 {
        match registrador {
            Registrador::A => self.a,
            Registrador::X => self.x,
            Registrador::Y => self.y,
        }
    }

    fn definir_registrador(&mut self, registrador: Registrador, valor: u8) {
        match registrador {
            Registrador::A => self.a = valor,
            Registrador::X => self.x = valor,
            Registrador::Y => self.y = valor,
        }
    }

    // -- endereçamento ----------------------------------------------------

    /// Endereço efetivo de uma fonte de memória e se cruzou página.
    /// `None` para imediato/acumulador. Ponteiros da página zero são lidos
    /// pelo barramento (RAM, sem efeito colateral) com volta na página.
    fn endereco_fonte(&mut self, fonte: Fonte) -> Option<(u16, bool)> {
        let (endereco, cruzou) = match fonte {
            Fonte::Imediato(_) | Fonte::Acumulador => return None,
            Fonte::PaginaZero(endereco) => (endereco as u16, false),
            Fonte::PaginaZeroX(endereco) => (endereco.wrapping_add(self.x) as u16, false),
            Fonte::PaginaZeroY(endereco) => (endereco.wrapping_add(self.y) as u16, false),
            Fonte::Absoluto(endereco) => (endereco, false),
            Fonte::AbsolutoX(base) => {
                let endereco = base.wrapping_add(self.x as u16);
                (endereco, base & 0xff00 != endereco & 0xff00)
            }
            Fonte::AbsolutoY(base) => {
                let endereco = base.wrapping_add(self.y as u16);
                (endereco, base & 0xff00 != endereco & 0xff00)
            }
            Fonte::IndiretoX(ponteiro) => {
                let ponteiro = ponteiro.wrapping_add(self.x);
                (self.ler_ponteiro_pagina_zero(ponteiro), false)
            }
            Fonte::IndiretoY(ponteiro) => {
                let base = self.ler_ponteiro_pagina_zero(ponteiro);
                let endereco = base.wrapping_add(self.y as u16);
                (endereco, base & 0xff00 != endereco & 0xff00)
            }
        };
        Some((endereco, cruzou))
    }

    fn ler_ponteiro_pagina_zero(&mut self, ponteiro: u8) -> u16 {
        let baixo = self.oraculo.ler_barramento(ponteiro as u16) as u16;
        let alto = self
            .oraculo
            .ler_barramento(ponteiro.wrapping_add(1) as u16) as u16;
        (alto << 8) | baixo
    }

    /// Valor de uma fonte e se o endereçamento cruzou página.
    fn ler_fonte(&mut self, fonte: Fonte) -> (u8, bool) {
        match fonte {
            Fonte::Imediato(valor) => (valor, false),
            Fonte::Acumulador => (self.a, false),
            _ => {
                let (endereco, cruzou) = self.endereco_fonte(fonte).expect("fonte de memoria");
                (self.oraculo.ler_barramento(endereco), cruzou)
            }
        }
    }

    fn endereco_destino(&mut self, destino: Destino) -> (u16, bool) {
        self.endereco_fonte(destino.como_fonte())
            .expect("destino sempre e memoria")
    }

    fn condicao_satisfeita(&self, condicao: Condicao) -> bool {
        match condicao {
            Condicao::CarryLimpo => self.p & CARRY == 0,
            Condicao::CarryDefinido => self.p & CARRY != 0,
            Condicao::Igual => self.p & ZERO != 0,
            Condicao::Diferente => self.p & ZERO == 0,
            Condicao::Negativo => self.p & NEGATIVO != 0,
            Condicao::PositivoOuZero => self.p & NEGATIVO == 0,
            Condicao::EstouroLimpo => self.p & ESTOURO == 0,
            Condicao::EstouroDefinido => self.p & ESTOURO != 0,
        }
    }

    // -- execução de um nó ------------------------------------------------

    /// Executa um nó, avança o relógio e devolve os ciclos gastos
    /// (base + página + desvio + DMA).
    fn executar_no(&mut self, no: &NoSemantico) -> u32 {
        let pc_atual = self.pc;
        let seguinte = pc_atual.wrapping_add(no.tamanho as u16);
        let mut proximo_pc = seguinte;
        let mut ciclos_extras: u32 = 0;
        // Ordem de fase do oráculo: ciclos base antes dos efeitos.
        self.oraculo.avancar_ciclos(no.ciclos_base as u32);
        // Cruzamento de página só cobra quando a tabela de opcodes diz que
        // cobra (leituras indexadas); escritas/RMW já pagam no base.
        let cobrar_pagina = |cruzou: bool, extras: &mut u32| {
            if cruzou && no.ciclo_extra_pagina {
                *extras += 1;
            }
        };

        match no.operacao {
            Operacao::Carregar(registrador, fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                self.definir_registrador(registrador, valor);
                self.flags_nz(valor);
            }
            Operacao::Armazenar(registrador, destino) => {
                let (endereco, _) = self.endereco_destino(destino);
                let valor = self.registrador(registrador);
                self.oraculo.escrever_barramento(endereco, valor);
            }
            Operacao::Transferir { de, para } => {
                let valor = self.registrador(de);
                self.definir_registrador(para, valor);
                self.flags_nz(valor);
            }
            Operacao::TransferirParaPilha => {
                self.sp = self.x;
            }
            Operacao::TransferirDaPilha => {
                self.x = self.sp;
                self.flags_nz(self.x);
            }
            Operacao::SomarComCarry(fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                self.somar(valor);
            }
            Operacao::SubtrairComCarry(fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                // SBC é ADC com o operando invertido (binário; sem decimal
                // no 2A03, a flag D não muda a aritmética).
                self.somar(!valor);
            }
            Operacao::ELogico(fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                self.a &= valor;
                self.flags_nz(self.a);
            }
            Operacao::OuLogico(fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                self.a |= valor;
                self.flags_nz(self.a);
            }
            Operacao::OuExclusivo(fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                self.a ^= valor;
                self.flags_nz(self.a);
            }
            Operacao::Comparar(registrador, fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                let diferenca = self.registrador(registrador).wrapping_sub(valor);
                self.definir_flag(CARRY, self.registrador(registrador) >= valor);
                self.flags_nz(diferenca);
            }
            Operacao::TestarBits(fonte) => {
                let (valor, cruzou) = self.ler_fonte(fonte);
                cobrar_pagina(cruzou, &mut ciclos_extras);
                self.definir_flag(ZERO, self.a & valor == 0);
                self.definir_flag(NEGATIVO, valor & 0x80 != 0);
                self.definir_flag(ESTOURO, valor & 0x40 != 0);
            }
            Operacao::DeslocarEsquerda(alvo) => {
                self.deslocar(alvo, |maquina, valor| {
                    maquina.definir_flag(CARRY, valor & 0x80 != 0);
                    valor << 1
                });
            }
            Operacao::DeslocarDireita(alvo) => {
                self.deslocar(alvo, |maquina, valor| {
                    maquina.definir_flag(CARRY, valor & 0x01 != 0);
                    valor >> 1
                });
            }
            Operacao::RotacionarEsquerda(alvo) => {
                self.deslocar(alvo, |maquina, valor| {
                    let carry_antigo = maquina.p & CARRY;
                    maquina.definir_flag(CARRY, valor & 0x80 != 0);
                    (valor << 1) | carry_antigo
                });
            }
            Operacao::RotacionarDireita(alvo) => {
                self.deslocar(alvo, |maquina, valor| {
                    let carry_antigo = maquina.p & CARRY;
                    maquina.definir_flag(CARRY, valor & 0x01 != 0);
                    (valor >> 1) | (carry_antigo << 7)
                });
            }
            Operacao::IncrementarMemoria(destino) => {
                let (endereco, _) = self.endereco_destino(destino);
                let valor = self
                    .oraculo
                    .ler_barramento(endereco)
                    .wrapping_add(1);
                self.oraculo.escrever_barramento(endereco, valor);
                self.flags_nz(valor);
            }
            Operacao::DecrementarMemoria(destino) => {
                let (endereco, _) = self.endereco_destino(destino);
                let valor = self
                    .oraculo
                    .ler_barramento(endereco)
                    .wrapping_sub(1);
                self.oraculo.escrever_barramento(endereco, valor);
                self.flags_nz(valor);
            }
            Operacao::IncrementarRegistrador(registrador) => {
                let valor = self.registrador(registrador).wrapping_add(1);
                self.definir_registrador(registrador, valor);
                self.flags_nz(valor);
            }
            Operacao::DecrementarRegistrador(registrador) => {
                let valor = self.registrador(registrador).wrapping_sub(1);
                self.definir_registrador(registrador, valor);
                self.flags_nz(valor);
            }
            Operacao::EmpilharA => {
                let valor = self.a;
                self.empilhar(valor);
            }
            Operacao::EmpilharStatus => {
                let valor = self.p | QUEBRA | NAO_USADO;
                self.empilhar(valor);
            }
            Operacao::DesempilharA => {
                self.a = self.desempilhar();
                self.flags_nz(self.a);
            }
            Operacao::DesempilharStatus => {
                self.p = (self.desempilhar() & !QUEBRA) | NAO_USADO;
            }
            Operacao::DesviarSe { condicao, destino } => {
                if self.condicao_satisfeita(condicao) {
                    // O destino do nó é canônico; executando pela janela
                    // espelhada do NROM-16K, o desvio relativo fica nela.
                    let destino = if self.programa.prg_16k && pc_atual < 0xc000 {
                        destino.wrapping_sub(0x4000)
                    } else {
                        destino
                    };
                    ciclos_extras += 1;
                    if seguinte & 0xff00 != destino & 0xff00 {
                        ciclos_extras += 1;
                    }
                    proximo_pc = destino;
                }
            }
            Operacao::Saltar(destino) => {
                proximo_pc = destino;
            }
            Operacao::SaltarIndireto(ponteiro) => {
                // Bug de página do 6502: o byte alto vem do início da
                // mesma página do ponteiro, não do endereço seguinte.
                let baixo = self.oraculo.ler_barramento(ponteiro) as u16;
                let endereco_alto = (ponteiro & 0xff00) | (ponteiro.wrapping_add(1) & 0x00ff);
                let alto = self.oraculo.ler_barramento(endereco_alto) as u16;
                proximo_pc = (alto << 8) | baixo;
            }
            Operacao::Chamar(destino) => {
                // Empilha o endereço do último byte da instrução; o RTS
                // soma 1 ao retornar.
                self.empilhar_u16(pc_atual.wrapping_add(2));
                proximo_pc = destino;
            }
            Operacao::Retornar => {
                proximo_pc = self.desempilhar_u16().wrapping_add(1);
            }
            Operacao::RetornarInterrupcao => {
                self.p = (self.desempilhar() & !QUEBRA) | NAO_USADO;
                proximo_pc = self.desempilhar_u16();
            }
            Operacao::Interromper => {
                self.empilhar_u16(pc_atual.wrapping_add(2));
                let status = self.p | QUEBRA | NAO_USADO;
                self.empilhar(status);
                self.p |= INIBIR_IRQ;
                proximo_pc = self.oraculo.vetor(0xfffe);
            }
            Operacao::LimparCarry => self.definir_flag(CARRY, false),
            Operacao::DefinirCarry => self.definir_flag(CARRY, true),
            Operacao::LimparDecimal => self.definir_flag(DECIMAL, false),
            Operacao::DefinirDecimal => self.definir_flag(DECIMAL, true),
            Operacao::PermitirInterrupcoes => self.definir_flag(INIBIR_IRQ, false),
            Operacao::InibirInterrupcoes => self.definir_flag(INIBIR_IRQ, true),
            Operacao::LimparEstouro => self.definir_flag(ESTOURO, false),
            Operacao::SemOperacao => {}
        }

        self.pc = proximo_pc;
        // Extras e DMA avançam depois dos efeitos. A paridade 513/514 do
        // DMA já foi decidida na escrita em $4014, com os ciclos base
        // adiantados, como na CPU do oráculo.
        let ciclos_dma = self.oraculo.ciclos_dma_pendentes();
        self.oraculo.avancar_ciclos(ciclos_extras + ciclos_dma);
        no.ciclos_base as u32 + ciclos_extras + ciclos_dma
    }

    /// ADC binário (SBC entra com o operando já invertido).
    fn somar(&mut self, valor: u8) {
        let carry = (self.p & CARRY) as u16;
        let soma = self.a as u16 + valor as u16 + carry;
        let resultado = soma as u8;
        self.definir_flag(CARRY, soma > 0xff);
        // Estouro: operandos de mesmo sinal, resultado de sinal oposto.
        self.definir_flag(
            ESTOURO,
            (self.a ^ resultado) & (valor ^ resultado) & 0x80 != 0,
        );
        self.a = resultado;
        self.flags_nz(resultado);
    }

    fn deslocar(
        &mut self,
        alvo: AlvoDeslocamento,
        transformar: impl Fn(&mut MaquinaIr, u8) -> u8,
    ) {
        match alvo {
            AlvoDeslocamento::Acumulador => {
                let resultado = transformar(self, self.a);
                self.a = resultado;
                self.flags_nz(resultado);
            }
            AlvoDeslocamento::Memoria(destino) => {
                let (endereco, _) = self.endereco_destino(destino);
                let valor = self.oraculo.ler_barramento(endereco);
                let resultado = transformar(self, valor);
                self.oraculo.escrever_barramento(endereco, resultado);
                self.flags_nz(resultado);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ir_semantica::elevar;

    fn rom_com_programa(prg: Vec<u8>) -> ines::Rom {
        let mut cabecalho = vec![0u8; 16];
        cabecalho[0..4].copy_from_slice(b"NES\x1a");
        cabecalho[4] = (prg.len() / (16 * 1024)) as u8;
        cabecalho[5] = 1; // CHR de 8 KiB
        let mut bytes = cabecalho;
        bytes.extend_from_slice(&prg);
        bytes.extend_from_slice(&vec![0u8; 8 * 1024]);
        ines::analisar(&bytes).unwrap()
    }

    fn por(prg: &mut [u8], endereco: u16, bytes: &[u8]) {
        let inicio = (endereco as usize) & 0x7fff;
        prg[inicio..inicio + bytes.len()].copy_from_slice(bytes);
    }

    fn vetores(prg: &mut [u8], nmi: u16, reset: u16, irq: u16) {
        let base = prg.len() - 6;
        prg[base..base + 2].copy_from_slice(&nmi.to_le_bytes());
        prg[base + 2..base + 4].copy_from_slice(&reset.to_le_bytes());
        prg[base + 4..base + 6].copy_from_slice(&irq.to_le_bytes());
    }

    /// ROM de brinquedo com NMI: o programa principal gira incrementando
    /// $10 e escrevendo na APU; o handler de NMI incrementa $11, zera a
    /// rolagem e faz DMA de OAM. Exercita desvio, chamada, pilha, ADC,
    /// efeitos de PPU/APU/DMA e a interrupção entre nós.
    fn rom_brinquedo_nmi() -> ines::Rom {
        let mut prg = vec![0u8; 32 * 1024];
        por(
            &mut prg,
            0xc000,
            &[
                0x78, // SEI
                0xa2, 0xff, // LDX #$FF
                0x9a, // TXS
                0xa9, 0x80, // LDA #$80
                0x8d, 0x00, 0x20, // STA $2000 (habilita NMI)
                0xa9, 0x1e, // LDA #$1E
                0x8d, 0x01, 0x20, // STA $2001 (renderização ligada)
                0x20, 0x20, 0xc0, // JSR $C020
                // laço principal em $C011:
                0xe6, 0x10, // INC $10
                0xa5, 0x10, // LDA $10
                0x18, // CLC
                0x69, 0x03, // ADC #$03
                0x85, 0x12, // STA $12
                0x8d, 0x00, 0x40, // STA $4000 (APU)
                0x4c, 0x11, 0xc0, // JMP $C011
            ],
        );
        por(
            &mut prg,
            0xc020,
            &[
                0xa9, 0x42, // LDA #$42
                0x48, // PHA
                0xa9, 0x00, // LDA #$00
                0x68, // PLA
                0x85, 0x13, // STA $13
                0x60, // RTS
            ],
        );
        por(
            &mut prg,
            0xc030,
            &[
                0xe6, 0x11, // INC $11
                0xa9, 0x00, // LDA #$00
                0x8d, 0x05, 0x20, // STA $2005
                0x8d, 0x05, 0x20, // STA $2005
                0xa9, 0x02, // LDA #$02
                0x8d, 0x14, 0x40, // STA $4014 (DMA de OAM)
                0x40, // RTI
            ],
        );
        vetores(&mut prg, 0xc030, 0xc000, 0xc030);
        rom_com_programa(prg)
    }

    #[test]
    fn diferencial_ir_contra_oraculo_com_nmi() {
        let rom = rom_brinquedo_nmi();

        // Referência: oráculo roda 6 quadros e produz o trace.
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let quadros_referencia = oraculo.executar_quadros(6, |_| 0);
        let programa = elevar(&rom, Some(oraculo.trace())).unwrap();
        assert_eq!(
            programa.relatorio.executadas_elevadas,
            programa.relatorio.instrucoes_executadas_no_trace,
            "tudo que executou tem que estar elevado: {}",
            programa.relatorio.resumo()
        );

        // IR: máquina nova, mesmo roteiro, mesmos quadros.
        let mut maquina = MaquinaIr::novo(&rom, programa).unwrap();
        let quadros_ir = maquina.executar_quadros(6, |_| 0).unwrap();

        assert_eq!(quadros_ir.len(), quadros_referencia.len());
        for (indice, (ir, referencia)) in quadros_ir
            .iter()
            .zip(quadros_referencia.iter())
            .enumerate()
        {
            assert_eq!(
                ir, referencia,
                "quadro {indice} divergiu entre IR e oraculo"
            );
        }
        // O handler de NMI rodou: $11 incrementou ao menos uma vez.
        assert!(quadros_ir.last().unwrap().ram[0x11] > 0);
        assert_eq!(quadros_ir.last().unwrap().ram[0x13], 0x42);
    }

    #[test]
    fn pc_fora_da_ir_e_erro_claro() {
        // Programa elevado só com a base estática, mas o reset salta para
        // uma rotina que a descoberta não alcança por nenhum caminho
        // estático... na prática: elevamos sem trace uma ROM cujo JMP
        // indireto cai em código não descoberto.
        let mut prg = vec![0u8; 32 * 1024];
        por(
            &mut prg,
            0xc000,
            &[
                0xa9, 0x00, // LDA #$00
                0x85, 0x10, // STA $10
                0xa9, 0xc1, // LDA #$C1
                0x85, 0x11, // STA $11
                0x6c, 0x10, 0x00, // JMP ($0010) -> $C100, não descoberto
            ],
        );
        por(&mut prg, 0xc100, &[0x4c, 0x00, 0xc1]); // JMP $C100
        por(&mut prg, 0xc030, &[0x40]); // RTI
        vetores(&mut prg, 0xc030, 0xc000, 0xc030);
        let rom = rom_com_programa(prg);

        let programa = elevar(&rom, None).unwrap();
        assert!(programa.no_em(0xc100).is_none());
        let mut maquina = MaquinaIr::novo(&rom, programa).unwrap();
        let erro = maquina.executar_quadro().unwrap_err();
        assert!(erro.contains("$C100"), "{erro}");
        assert!(erro.contains("nao elevado"), "{erro}");
    }

    #[test]
    fn diferencial_amplo_contra_oraculo() {
        // Programa montado a mao (rotulos: laco $C02B, sub $C0AE,
        // NMI $C0B7, IRQ $C0D4) exercitando a maior parte dos mnemonicos:
        // shifts/rotates em A e memoria, BIT, CMP/CPX/CPY com desvios,
        // ADC/SBC com estouro, EOR/ORA/AND, INC/DEC, pilha, transferencias,
        // enderecamento indireto X/Y, absoluto X cruzando pagina, leitura
        // de joypad com strobe, escrita $2005/$2006/$2007 no NMI, IRQ de
        // quadro da APU reconhecida em $4015 e JMP indireto pela pagina
        // zero fechando o laco.
        let mut prg = vec![0u8; 32 * 1024];
        por(
            &mut prg,
            0xc000,
            &[
                0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xa9, 0x90, 0x8d, 0x00, 0x20, 0xa9, 0x0a, 0x8d, 0x01, 0x20, 0xa9,
                0xf0, 0x85, 0x20, 0xa9, 0xc1, 0x85, 0x21, 0xa9, 0x10, 0x85, 0x52, 0xa9, 0xc2, 0x85, 0x53, 0xa9,
                0x2b, 0x85, 0x24, 0xa9, 0xc0, 0x85, 0x25, 0x20, 0xae, 0xc0, 0x58, 0xe6, 0x30, 0xa5, 0x30, 0x29,
                0x0f, 0xaa, 0xbd, 0xf8, 0xc1, 0x9d, 0x00, 0x04, 0x0a, 0x26, 0x40, 0x4a, 0x66, 0x40, 0xc9, 0x20,
                0x90, 0x02, 0xe6, 0x41, 0x2c, 0x02, 0x20, 0x10, 0x02, 0xe6, 0x45, 0xad, 0x16, 0x40, 0x85, 0x42,
                0xad, 0x17, 0x40, 0x85, 0x43, 0xa9, 0x01, 0x8d, 0x16, 0x40, 0xa9, 0x00, 0x8d, 0x16, 0x40, 0xa4,
                0x30, 0xb1, 0x20, 0x85, 0x44, 0xa2, 0x02, 0xa1, 0x50, 0x85, 0x46, 0x38, 0xe9, 0x01, 0x18, 0x69,
                0x7f, 0x70, 0x02, 0xe6, 0x47, 0x49, 0xff, 0x09, 0x0f, 0xe0, 0x02, 0xd0, 0x02, 0xe6, 0x48, 0xc0,
                0x10, 0xb0, 0x02, 0xe6, 0x49, 0xee, 0x00, 0x05, 0xce, 0x00, 0x05, 0xc6, 0x4a, 0x06, 0x4b, 0x46,
                0x4b, 0x86, 0x4c, 0x84, 0x4d, 0x8e, 0x00, 0x06, 0x8c, 0x01, 0x06, 0xca, 0xe8, 0x88, 0xc8, 0x8a,
                0xa8, 0x98, 0xaa, 0xba, 0x08, 0x48, 0x68, 0x28, 0xf8, 0xd8, 0xb8, 0x6c, 0x24, 0x00, 0xa9, 0x42,
                0x48, 0xa9, 0x00, 0x68, 0x85, 0x13, 0x60, 0xe6, 0x11, 0xad, 0x02, 0x20, 0xa9, 0x20, 0x8d, 0x06,
                0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20, 0xa5, 0x11, 0x8d, 0x07, 0x20, 0xa9, 0x00, 0x8d, 0x05, 0x20,
                0x8d, 0x05, 0x20, 0x40, 0xad, 0x15, 0x40, 0x85, 0x14, 0xe6, 0x15, 0x40,
            ],
        );
        // Tabela de dados lida pelos modos indexados/indiretos.
        for i in 0..0x120usize {
            prg[0x01f0 + i] = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        vetores(&mut prg, 0xc0b7, 0xc000, 0xc0d4);
        let rom = rom_com_programa(prg);

        let roteiro = |quadro: u64| match quadro % 3 {
            0 => crate::botoes::DIREITA | crate::botoes::A,
            1 => crate::botoes::START,
            _ => 0,
        };
        let mut oraculo = Oraculo::novo(&rom).unwrap();
        let quadros_referencia = oraculo.executar_quadros(8, roteiro);
        let programa = elevar(&rom, Some(oraculo.trace())).unwrap();
        assert_eq!(
            programa.relatorio.executadas_elevadas,
            programa.relatorio.instrucoes_executadas_no_trace,
            "{}",
            programa.relatorio.resumo()
        );
        // O JMP ($0024) do fim do laco foi resolvido pelo trace para $C02B.
        assert!(programa
            .relatorio
            .saltos_indiretos_resolvidos_por_trace
            .values()
            .any(|alvos| alvos.contains(&0xc02b)));

        let mut maquina = MaquinaIr::novo(&rom, programa).unwrap();
        let quadros_ir = maquina.executar_quadros(8, roteiro).unwrap();
        for (indice, (ir, referencia)) in quadros_ir
            .iter()
            .zip(quadros_referencia.iter())
            .enumerate()
        {
            assert_eq!(ir, referencia, "quadro {indice} divergiu entre IR e oraculo");
        }
        let ultimo = quadros_ir.last().unwrap();
        assert!(ultimo.ram[0x11] > 0, "handler de NMI nao rodou");
        assert!(ultimo.ram[0x15] > 0, "handler de IRQ da APU nao rodou");
        assert_eq!(ultimo.ram[0x13], 0x42);
    }
}
