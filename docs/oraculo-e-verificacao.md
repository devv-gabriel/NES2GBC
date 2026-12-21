# Oráculo fiel e verificação

A regra do projeto: nenhuma afirmação de correção sem evidência
medida, e nenhuma camada de verificação substituindo a outra.
Simulador próprio é ajuda de depuração, nunca prova.

## O oráculo (máquina semântica do NES)

`crates/semantica/src/oraculo.rs`: CPU 6502 completa (151 opcodes,
flags exatas, bug de página do `JMP` indireto), PPU com loopy
v/t/x/w, buffer `$2007`, paleta/espelhos, DMA de OAM 513/514,
temporização 262×341, sprite 0 hit por sobreposição real de pixels,
APU com length/envelope/frame counter e IRQ, joypads. DMC só
registradores. Produz verdade por quadro e trace completo.

Um achado de integração que vale registrar: a ordem de fase é
relógio base → efeitos → extras/DMA. Sem isso, o polling
`LDA $2002 / BPL` com NMI do Antarctic Adventure trava. Corrigido
nos dois lados (oráculo e interpretador da IR), com teste de
regressão.

Desempenho do oráculo: 1.800 quadros do roteiro em 2,60 s
(~691 quadros/s, ~11,5× tempo real) — folga para rodar roteiros
longos e fuzz de estados no PC.

## Validação externa do oráculo (FCEUX)

Mesmo roteiro determinístico no FCEUX 2.6.5 headless (Xvfb + Lua),
cabeçalho corrigido para espelhamento vertical no FCEUX:

- Soma da RAM diferindo de 1 por trechos longos (padrão de RAM
  inicial do FCEUX contra zerada nossa), PC no mesmo laço.
- Quadro 300 da partida: **4 bytes diferentes de 2.048**.
- NMI em 1.800 quadros só-título: FCEUX 1.795 × oráculo 1.798.
- **Limite honesto**: quadros posteriores divergem (centenas de
  bytes no quadro 600). Causas candidatas não separadas: RAM
  inicial, fase de amostragem, temporização fina. O oráculo **não**
  é declarado idêntico ao FCEUX. ROMs de teste públicas não estavam
  no ambiente; o dispositivo é validado por testes sintéticos
  próprios mais esta comparação.

## Diferencial IR × oráculo

IR interpretada por CPU separada, comparada quadro a quadro
(`QuadroReferencia` inteiro: RAM, OAM, paleta, hash de VRAM,
efeitos, escritas de APU):

- Roteiro com Start e partida: **1.800 quadros, 0 divergências**.
- Roteiro só-título: **1.800 quadros, 0 divergências**.
- Diferencial longo da etapa 7: **32.400 quadros, 0 divergências**
  em seis roteiros (sem entrada, partida parada/variada, SELECT uma
  e duas vezes, exploração de menus/partida). União de 3.328
  endereços executados, 100,0% elevados; valores de cena RAM `$00`
  de `$00` a `$05`, 117 transições. Não provado como cena rotulada:
  LEVEL 1/2/3 individual, fases avançadas, fim de fase, Game Over,
  pausa.

Prova CPU + elevação. O modelo de dispositivos compartilhado não é
provado aqui (ver validação externa acima).

## Diferencial ROM × oráculo

ROM gerada rodando no PyBoy (modo CGB) contra o oráculo, mesmo
número de quadros de lógica: no título (quadros 300/600) divergência
de 8 de 2.048 bytes de RAM (contadores/pilha), OAM e paleta
idênticas. Na etapa 7, roteiro com Start/direcional: 8 bytes
diferentes no quadro 300, 325 no 600 e 149 no 900 (mínimos com
deslocamento de ±5 quadros: 8, 320 e 91). Roteiro com entrada e
quadros tardios divergem por fase/amostragem, driver de áudio
desacoplado e sprite 0 virtual — mesma classe já declarada na
validação do oráculo.

## Suíte e soak

- `cargo test --release --workspace`: **150/150** (etapa 15; histórico: 137/137 na etapa 14, 125/125 na etapa 10, 121/121 na etapa 9, 114/114 na etapa 8), incluindo flags
  de ADC/SBC/CMP exaustivas (256×256×2 casos cada) contra fórmulas
  independentes, descoberta, elevação, máquina GBC e integração
  semântica.
- Soak no PyBoy CGB: **36.000 quadros GBC** (~10 min emulados) com
  Start e direcional, sem congelar nem cair na armadilha. Um
  congelamento pode chegar um minuto depois do início da partida —
  soak curto não prova nada.
- Áudio provado por **captura** (amostras e FFT contra as notas
  esperadas), nunca só por log de registrador. Silêncio na captura
  significa conversão não terminada.

## Hardware real

A camada que manda: GBC kiwi CGB-001 + flashcart GB Pro+ REV.H, com
vídeo gravado por Gabriel.

O que o vídeo da etapa 5 provou: gravação na flash e boot, título e
menu navegáveis, mapa sem barra preta, partida contínua ~90 s sem
congelar, música no andamento (~99%, loop de 25,7 s igual ao
emulador). O que ele pegou e o emulador não mostrava: HUD da
partida ausente e título/menu degradados — causa raiz encontrada
(histerese da faixa lendo a variável errada; fase do split diferente
no hardware) e corrigida na etapa 6, **aguardando reteste no
aparelho**. Fluidez fina e flicker a 60 Hz não são mensuráveis num
vídeo comprimido a ~30 fps; som em frases na gravação pode ser canal
fraco no hardware ou gate do celular — indistinguível pelo vídeo,
declarado.

SameBoy ainda não foi testado. Nenhuma etapa declara 100% antes do
teste no hardware quando a mudança toca apresentação, bancos ou
despacho.
