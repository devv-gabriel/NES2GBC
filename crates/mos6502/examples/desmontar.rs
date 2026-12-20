// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

fn main() {
    let rom = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let inicio = u16::from_str_radix(&std::env::args().nth(2).unwrap(), 16).unwrap();
    let fim = u16::from_str_radix(&std::env::args().nth(3).unwrap(), 16).unwrap();
    let prg = &rom[16..16 + 16384];
    let mut pc = inicio;
    while pc < fim {
        let off = (pc - 0xc000) as usize;
        match mos6502::decodificar(&prg[off..off + 3]) {
            Ok(i) => { println!("${pc:04X}: {}", i.formatar(pc)); pc += i.tamanho as u16; }
            Err(_) => { println!("${pc:04X}: .byte {:02X}", prg[off]); pc += 1; }
        }
    }
}
