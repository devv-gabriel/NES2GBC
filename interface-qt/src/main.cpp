// nes2gbc — recompilador semântico de NES para Game Boy Color.
// Copyright (C) 2026 Gabriel Santos
// SPDX-License-Identifier: GPL-3.0-only
//
// Este programa é software livre: você pode redistribuí-lo e/ou
// modificá-lo sob os termos da GNU General Public License, versão 3,
// conforme publicada pela Free Software Foundation. Veja o arquivo LICENSE.

// nes2gbc — interface gráfica Qt 6.
//
// A GUI é a porta de entrada do projeto: ROM de NES entra, ROM de Game
// Boy Color sai. Todo o trabalho pesado fica no núcleo Rust (executável
// `nes2gbc` ao lado da GUI), chamado via QProcess; a interface só coleta
// caminhos/opções, mostra o relatório e o estado de cada etapa.
//
// Estado honesto: analisar e gerar pelo caminho semântico funcionam
// para mapper 0 (NROM), 2 (UxROM, CHR RAM) e 3 (CNROM); MMC1 tem
// oráculo/IR provados, mas ainda sem ROM .gbc gerada (etapa 8).
// com IR, backend SM83, runtime e shim de PPU/joypad. Gerar arquivo não
// é o mesmo que converter bem: o relatório do núcleo traz um veredito
// explícito (sem risco conhecido ou COM RISCO, com os motivos), e a GUI
// mostra esse veredito em vez de declarar sucesso silencioso.
//
// Perfil de configuração: Automático (padrão, igual ao comportamento
// sem perfil) deixa o núcleo detectar pelo ROM; também dá para forçar
// um perfil embutido (genérico, por mapper ou de jogo conhecido) ou um
// arquivo .perfil do usuário, ver o perfil detectado com a origem de
// cada decisão e exportar o perfil detectado para arquivo.
//
// Idiomas: português é o padrão/principal; inglês e espanhol são
// selecionáveis no seletor no topo da janela, a preferência fica
// lembrada via QSettings e a janela se re-traduz na hora, sem
// reiniciar. Sem Qt Linguist/.qm de propósito: os textos vivem numa
// tabela própria neste arquivo (struct TextosGui, um conjunto por
// idioma), para o build no Windows continuar simples. Com inglês ou
// espanhol selecionado, a GUI passa --idioma en/es ao núcleo de forma
// tolerante (só passa a flag; não depende da resposta traduzida para
// funcionar). Em português nenhuma flag vai, igual ao comportamento de
// sempre. O relatório do núcleo segue em pt-BR enquanto a CLI não
// traduzir; a GUI não tenta traduzir a saída do núcleo.
//
// Rede neural desta ROM (etapa 15): painel com treino por perfil de
// ROM (CRC), precisão por frente, ligar/desligar frente e
// exportar/importar o perfil treinado junto do .perfil. Contrato
// esperado do núcleo (frente do backend, em paralelo):
//   nes2gbc rede treinar <rom.nes> [--perfil ...] [--idioma en|es]
//   nes2gbc rede estado <rom.nes> [--perfil ...] [--idioma en|es]
//   nes2gbc rede exportar <rom.nes> <saida.perfil> [--idioma en|es]
//   nes2gbc rede importar <rom.nes> <entrada.perfil> [--idioma en|es]
// imprimindo por frente linhas no formato já usado pelo comando
// `rede` da etapa 14:
//   rede.<frente>: treino N held-out N precisao X% (regra Y%) ...
// Enquanto o núcleo não suportar, a GUI chama de forma defensiva:
// erro claro nos três idiomas, precisão cai para o comando `rede`
// existente (geral, declarada como geral) e nada é fingido. Ligar
// frente usa o que o perfil já aceita hoje: --ajuste
// rede.<frente>=sim (mais desempenho.rede_neural=sim); frente
// desmarcada não passa nada e vale o perfil. Treino é local no PC,
// nada sai da máquina; a rede propõe, a prova determinística dispõe,
// e se a precisão cair a frente volta ao determinístico com a GUI
// declarando no painel e no relatório.
//
// Relatar problema nesta ROM (etapa 15): canal de retorno do usuário
// para o perfil. Botão visível abre diálogo com categoria, momento/
// cena, descrição livre e anexo opcional (captura/foto/vídeo do
// hardware); a lista de problemas conhecidos mostra o estado de cada
// um (relatado, corrigido na conversão, aguardando reteste). O relato
// vira dado rotulado no perfil da ROM, prioridade de treino/correção,
// tudo local e exportável junto do perfil. Contrato esperado do
// núcleo (backend em paralelo):
//   nes2gbc relato registrar <rom.nes> --categoria <chave>
//       --descricao <texto> [--momento <texto>] [--anexo <arquivo>]
//       [--perfil ...] [--idioma en|es]
//   nes2gbc relato listar <rom.nes> [--perfil ...] [--idioma en|es]
// com chaves de categoria cor|mapa|hud_contador|grafico_buracos|som|
// lentidao|controle|progressao|travou e, na saída (registrar, listar
// ou qualquer relatório que os reporte), uma linha por problema:
//   problema.<categoria>: estado=relatado|corrigido|aguardando_reteste <detalhe>
// Enquanto o núcleo não suportar, a GUI chama de forma defensiva:
// erro claro nos três idiomas, relato declarado NÃO salvo e rascunho
// mantido para reenviar; nada é fingido.
//
// Sobre e Manual (etapa 15): botões visíveis na linha do título (F1
// abre o Manual, Shift+F1 o Sobre). O Sobre declara nome, versão,
// desenvolvedor, e-mail, repositório, licença GPL v3 e a origem do
// código (próprio; núcleo Rust sem dependências externas; GUI Qt 6;
// rede neural própria local; NESdev Wiki e Pan Docs só como
// referência de hardware; PyBoy/FCEUX só ferramentas de teste fora
// do produto) e que a licença cobre o conversor, não os ROMs do
// usuário. O Manual é embutido, legível offline nos três idiomas,
// com índice de seções e busca simples; resume docs/ sem contradizer
// números nem limites — o relatório de cada conversão continua
// sendo a verdade daquela ROM.

#include <QApplication>
#include <QCheckBox>
#include <QComboBox>
#include <QDialog>
#include <QFormLayout>
#include <QDir>
#include <QFile>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QFileDialog>
#include <QFileInfo>
#include <QFontDatabase>
#include <QGridLayout>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMainWindow>
#include <QMessageBox>
#include <QMimeData>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QShortcut>
#include <QPixmap>
#include <QPainter>
#include <QProcess>
#include <QPushButton>
#include <QRegularExpression>
#include <QScrollArea>
#include <QSettings>
#include <QSignalBlocker>
#include <QStandardPaths>
#include <QStatusBar>
#include <QTextBrowser>
#include <QTextCursor>
#include <QTimer>
#include <QUrl>
#include <QVBoxLayout>
#include <QWidget>

#include <array>
#include <functional>
#include <vector>

namespace {

// Fonte única da versão: o CMake lê [workspace.package] version do
// Cargo.toml da raiz e passa NES2GBC_VERSAO na compilação (ver
// interface-qt/CMakeLists.txt). Título da janela, boas-vindas,
// checagem do núcleo, Sobre e Manual usam esta constante — mudar a
// versão é mudar o Cargo.toml, sem dessincronizar a GUI. O literal
// abaixo é só reserva para compilar main.cpp fora do CMake; se ele
// um dia divergir do Cargo.toml, o Cargo.toml é quem manda.
// A GUI e o núcleo são versionados juntos; núcleo de outra versão
// (por exemplo um target/release velho) é recusado com aviso, não
// usado em silêncio.
#ifndef NES2GBC_VERSAO
#define NES2GBC_VERSAO "0.6.0"
#endif
const QString VERSAO_NES2GBC = QStringLiteral(NES2GBC_VERSAO);
// Etapa da máquina semântica desta entrega (rótulo, não versão: a
// versão é a do Cargo.toml acima).
const int ETAPA_NES2GBC = 15;
// Identidade do projeto, mostrada no Sobre. Nomes próprios/URLs não
// se traduzem; os rótulos ao redor deles vivem na tabela de textos.
const QString NOME_DESENVOLVEDOR = QStringLiteral("Gabriel Santos");
const QString EMAIL_DESENVOLVEDOR = QStringLiteral("dev.os@outlook.com");
const QString URL_REPOSITORIO =
    QStringLiteral("https://github.com/devv-gabriel/NES2GBC");
const QString URL_LICENCA = QStringLiteral(
    "https://github.com/devv-gabriel/NES2GBC/blob/main/LICENSE");

// ---------------------------------------------------------------------
// Tabela de textos da interface (pt/en/es).
//
// Cada campo é um texto visível da GUI; os três conjuntos abaixo têm
// exatamente os mesmos campos. Campo esquecido num idioma fica nullptr
// e aparece na revisão; não há texto de interface fora desta tabela,
// exceto nomes próprios/neutros (nes2gbc, Mapper 0/NROM, Antarctic
// Adventure, extensões, "[ok]") e os argumentos da CLI.
// ---------------------------------------------------------------------

enum class Idioma { Portugues, Ingles, Espanhol };

struct TextosGui {
    const char *boas_vindas = nullptr;
    const char *idioma_alterado = nullptr;
    const char *rotulo_idioma = nullptr;
    const char *subtitulo = nullptr;
    const char *etapas = nullptr;
    const char *grupo_entrada_saida = nullptr;
    const char *rotulo_entrada = nullptr;
    const char *dica_entrada = nullptr;
    const char *rotulo_saida = nullptr;
    const char *dica_saida = nullptr;
    const char *procurar = nullptr;
    const char *dialogo_escolher_nes = nullptr;
    const char *filtro_nes = nullptr;
    const char *dialogo_onde_gerar = nullptr;
    const char *filtro_gbc = nullptr;
    const char *opcao_detalhes = nullptr;
    const char *rotulo_perfil = nullptr;
    const char *perfil_automatico = nullptr;
    const char *perfil_generico = nullptr;
    const char *perfil_arquivo = nullptr;
    const char *dica_combo_perfil = nullptr;
    const char *dica_procurar_perfil = nullptr;
    const char *botao_ver_perfil = nullptr;
    const char *dica_ver_perfil = nullptr;
    const char *botao_exportar_perfil = nullptr;
    const char *dica_exportar_perfil = nullptr;
    const char *botao_analisar = nullptr;
    const char *botao_gerar = nullptr;
    const char *botao_teste = nullptr;
    const char *botao_salvar = nullptr;
    const char *rotulo_relatorio = nullptr;
    const char *arraste_nes = nullptr;
    const char *rom_entrada = nullptr;
    const char *nucleo_nao_encontrado_aviso = nullptr;
    const char *nucleo_nao_encontrado_erro = nullptr;
    const char *nucleo_sem_resposta = nullptr;
    const char *versao_diferente = nullptr;
    const char *versao_nada = nullptr;
    const char *status_nucleo = nullptr;
    const char *status_nucleo_ausente = nullptr;
    const char *status_concluido = nullptr;
    const char *status_terminou_erro = nullptr;
    const char *status_nucleo_nao_iniciou = nullptr;
    const char *status_relatorio_salvo = nullptr;
    const char *status_perfil = nullptr;
    const char *validar_perfil_sem_arquivo = nullptr;
    const char *perfil_nao_existe = nullptr;
    const char *rotulo_arquivo_perfil = nullptr;
    const char *dialogo_escolher_perfil = nullptr;
    const char *filtro_perfil = nullptr;
    const char *dialogo_exportar_perfil = nullptr;
    const char *filtro_perfil_exportar = nullptr;
    const char *escolha_rom = nullptr;
    const char *entrada_nao_existe = nullptr;
    const char *escolha_saida = nullptr;
    const char *sobrescrever = nullptr;
    const char *rom_gerado = nullptr;
    const char *perfil_exportado = nullptr;
    const char *dialogo_rom_teste = nullptr;
    const char *filtro_nes_simples = nullptr;
    const char *dialogo_salvar_relatorio = nullptr;
    const char *filtro_texto = nullptr;
    const char *nao_consegui_escrever = nullptr;
    const char *operacao_em_andamento = nullptr;
    const char *nucleo_timeout = nullptr;
    const char *nucleo_nao_iniciou_erro = nullptr;
    const char *erro_codigo = nullptr;
    const char *titulo_analisando = nullptr;
    const char *titulo_gerando = nullptr;
    const char *titulo_consultando_perfil = nullptr;
    const char *titulo_exportando_perfil = nullptr;
    const char *titulo_gerando_teste = nullptr;
    const char *grupo_opcoes = nullptr;
    const char *rotulo_hud = nullptr;
    const char *hud_perfil = nullptr;
    const char *hud_automatico = nullptr;
    const char *hud_refluxo = nullptr;
    const char *hud_comprimida = nullptr;
    const char *hud_desligado = nullptr;
    const char *dica_hud = nullptr;
    const char *rotulo_paleta = nullptr;
    const char *paleta_perfil = nullptr;
    const char *paleta_viva = nullptr;
    const char *paleta_fiel = nullptr;
    const char *paleta_legada = nullptr;
    const char *dica_paleta = nullptr;
    const char *rotulo_resumo = nullptr;
    const char *resumo_inicial = nullptr;
    const char *grupo_rede = nullptr;
    const char *rede_explicacao = nullptr;
    const char *botao_treinar_rom = nullptr;
    const char *dica_treinar_rom = nullptr;
    const char *botao_precisao_rede = nullptr;
    const char *dica_precisao_rede = nullptr;
    const char *botao_exportar_treinado = nullptr;
    const char *dica_exportar_treinado = nullptr;
    const char *botao_importar_treinado = nullptr;
    const char *dica_importar_treinado = nullptr;
    const char *opcao_autotreino = nullptr;
    const char *dica_autotreino = nullptr;
    const char *dica_frente_rede = nullptr;
    const char *rede_sem_precisao = nullptr;
    const char *rede_precisao = nullptr;
    const char *rede_status_inicial = nullptr;
    const char *rede_treinado_ok = nullptr;
    const char *rede_estado_ok = nullptr;
    const char *rede_precisao_geral_nota = nullptr;
    const char *rede_nao_suportado = nullptr;
    const char *rede_autotreino_falhou = nullptr;
    const char *rede_exportado_ok = nullptr;
    const char *rede_importado_ok = nullptr;
    const char *rede_fallback_declarado = nullptr;
    const char *titulo_treinando_rede = nullptr;
    const char *titulo_precisao_rede = nullptr;
    const char *titulo_exportando_treinado = nullptr;
    const char *titulo_importando_treinado = nullptr;
    const char *dialogo_exportar_treinado = nullptr;
    const char *dialogo_importar_treinado = nullptr;
    const char *frente_codigo_dado = nullptr;
    const char *frente_saltos = nullptr;
    const char *frente_flags = nullptr;
    const char *frente_hram = nullptr;
    const char *frente_rotinas = nullptr;
    const char *frente_camera_hud = nullptr;
    const char *frente_audio = nullptr;
    const char *frente_ilegais = nullptr;
    const char *frente_mapper_irq = nullptr;
    const char *frente_camera_jogador = nullptr;
    const char *frente_audio_detalhe = nullptr;
    const char *frente_sram_bateria = nullptr;
    const char *frente_especiais = nullptr;
    const char *grupo_relato = nullptr;
    const char *relato_explicacao = nullptr;
    const char *botao_relatar = nullptr;
    const char *dica_relatar = nullptr;
    const char *botao_problemas_conhecidos = nullptr;
    const char *dica_problemas_conhecidos = nullptr;
    const char *rotulo_problemas_conhecidos = nullptr;
    const char *relato_lista_vazia = nullptr;
    const char *relato_status_inicial = nullptr;
    const char *relato_lista_atualizada = nullptr;
    const char *relato_lista_vazia_nucleo = nullptr;
    const char *titulo_dialogo_relato = nullptr;
    const char *relato_dialogo_explicacao = nullptr;
    const char *relato_rom_atual = nullptr;
    const char *rotulo_categoria_relato = nullptr;
    const char *dica_categoria_relato = nullptr;
    const char *categoria_cor = nullptr;
    const char *categoria_mapa = nullptr;
    const char *categoria_hud_contador = nullptr;
    const char *categoria_grafico_buracos = nullptr;
    const char *categoria_som = nullptr;
    const char *categoria_lentidao = nullptr;
    const char *categoria_controle = nullptr;
    const char *categoria_progressao = nullptr;
    const char *categoria_travou = nullptr;
    const char *rotulo_momento_relato = nullptr;
    const char *dica_momento_relato = nullptr;
    const char *exemplo_momento_relato = nullptr;
    const char *rotulo_descricao_relato = nullptr;
    const char *dica_descricao_relato = nullptr;
    const char *exemplo_descricao_relato = nullptr;
    const char *rotulo_anexo_relato = nullptr;
    const char *dica_anexo_relato = nullptr;
    const char *exemplo_anexo_relato = nullptr;
    const char *botao_anexar_relato = nullptr;
    const char *botao_limpar_anexo_relato = nullptr;
    const char *dialogo_anexar_relato = nullptr;
    const char *filtro_anexo_relato = nullptr;
    const char *botao_enviar_relato = nullptr;
    const char *botao_cancelar_relato = nullptr;
    const char *relato_sem_descricao = nullptr;
    const char *relato_anexo_nao_existe = nullptr;
    const char *relato_enviado_ok = nullptr;
    const char *relato_nao_suportado = nullptr;
    const char *relato_listar_nao_suportado = nullptr;
    const char *titulo_enviando_relato = nullptr;
    const char *titulo_listando_problemas = nullptr;
    const char *estado_relatado = nullptr;
    const char *estado_corrigido = nullptr;
    const char *estado_aguardando_reteste = nullptr;
    const char *relato_item = nullptr;
    const char *relato_item_sem_detalhe = nullptr;
    const char *botao_manual = nullptr;
    const char *dica_manual = nullptr;
    const char *botao_sobre = nullptr;
    const char *dica_sobre = nullptr;
    const char *titulo_dialogo_sobre = nullptr;
    const char *sobre_versao = nullptr;
    const char *sobre_descricao = nullptr;
    const char *sobre_desenvolvedor = nullptr;
    const char *sobre_email = nullptr;
    const char *sobre_repositorio = nullptr;
    const char *sobre_licenca_titulo = nullptr;
    const char *sobre_licenca_texto = nullptr;
    const char *sobre_origem_titulo = nullptr;
    const char *sobre_origem_texto = nullptr;
    const char *sobre_aviso_roms = nullptr;
    const char *botao_fechar = nullptr;
    const char *titulo_dialogo_manual = nullptr;
    const char *manual_introducao = nullptr;
    const char *manual_secoes = nullptr;
    const char *rotulo_busca_manual = nullptr;
    const char *dica_busca_manual = nullptr;
    const char *botao_buscar_manual = nullptr;
    const char *manual_busca_nao_encontrada = nullptr;
    const char *manual_converter_titulo = nullptr;
    const char *manual_converter_texto = nullptr;
    const char *manual_perfis_titulo = nullptr;
    const char *manual_perfis_texto = nullptr;
    const char *manual_idiomas_titulo = nullptr;
    const char *manual_idiomas_texto = nullptr;
    const char *manual_rede_titulo = nullptr;
    const char *manual_rede_texto = nullptr;
    const char *manual_relato_titulo = nullptr;
    const char *manual_relato_texto = nullptr;
    const char *manual_tela_titulo = nullptr;
    const char *manual_tela_texto = nullptr;
    const char *manual_mappers_titulo = nullptr;
    const char *manual_mappers_texto = nullptr;
    const char *manual_cli_titulo = nullptr;
    const char *manual_cli_texto = nullptr;
    const char *manual_requisitos_titulo = nullptr;
    const char *manual_requisitos_texto = nullptr;
    const char *manual_problemas_titulo = nullptr;
    const char *manual_problemas_texto = nullptr;
    const char *atalhos = nullptr;
};

TextosGui textos_portugues() {
    TextosGui t;
    t.boas_vindas =
        "Bem-vindo ao nes2gbc. Escolha um ROM de NES (.nes), confira onde o "
        "ROM de Game Boy Color (.gbc) vai sair e clique em Analisar ou em "
        "Gerar ROM .gbc.\n"
        "Você também pode arrastar o arquivo .nes para esta janela. "
        "Nesta versão (%1): mapper 0 (NROM), 2 (UxROM) e 3 "
        "(CNROM) pelo caminho semântico; MMC1 ainda sem .gbc. "
        "O perfil de configuração em Automático detecta pelo ROM; dá "
        "para forçar um perfil, usar um arquivo .perfil, ver o perfil "
        "detectado e exportá-lo. "
        "O painel Rede neural desta ROM treina a rede no perfil do jogo, localmente. Gerar não promete jogo perfeito: leia o relatório.";
    t.idioma_alterado =
        "Idioma da interface: português. O relatório do núcleo continua "
        "em português.";
    t.rotulo_idioma = "Idioma:";
    t.subtitulo =
        "Recompilador estático de NES para Game Boy Color — "
        "o ROM entra, o .gbc sai.";
    t.etapas =
        "Etapas:  %1 Entrada .nes   %2 Análise e descoberta (M0/M1)   "
        "%3 IR (M2)   %4 Backend SM83 + runtime (M3)   "
        "%5 Vídeo/joypad (M4)   %6 Saída .gbc";
    t.grupo_entrada_saida = "Entrada e saída";
    t.rotulo_entrada = "ROM de NES (entrada):";
    t.dica_entrada = "Caminho do arquivo .nes";
    t.rotulo_saida = "ROM .gbc (saída):";
    t.dica_saida = "Onde o ROM de Game Boy Color será gerado";
    t.procurar = "Procurar…";
    t.dialogo_escolher_nes = "Escolher ROM de NES";
    t.filtro_nes = "ROM de NES (*.nes);;Todos os arquivos (*)";
    t.dialogo_onde_gerar = "Onde gerar o ROM .gbc";
    t.filtro_gbc = "ROM de Game Boy Color (*.gbc)";
    t.opcao_detalhes = "Relatório detalhado (funções, blocos e instruções)";
    t.rotulo_perfil = "Perfil de configuração:";
    t.perfil_automatico = "Automático (padrão)";
    t.perfil_generico = "Genérico";
    t.perfil_arquivo = "Arquivo de perfil…";
    t.dica_combo_perfil =
        "Automático detecta o perfil pelo ROM (mapper e jogo "
        "conhecido), igual ao comportamento sem perfil. Escolha um "
        "perfil para forçar a configuração, ou um arquivo .perfil "
        "exportado antes.";
    t.dica_procurar_perfil = "Escolher outro arquivo .perfil";
    t.botao_ver_perfil = "Ver perfil detectado";
    t.dica_ver_perfil =
        "Mostra no relatório o perfil detectado e a origem de cada "
        "decisão, já com o perfil selecionado aplicado";
    t.botao_exportar_perfil = "Exportar perfil…";
    t.dica_exportar_perfil =
        "Salva o perfil detectado deste ROM num arquivo .perfil, "
        "para editar e reutilizar depois";
    t.botao_analisar = "Analisar ROM";
    t.botao_gerar = "Gerar ROM .gbc";
    t.botao_teste = "Gerar ROM sintética de teste…";
    t.botao_salvar = "Salvar relatório…";
    t.rotulo_relatorio = "Relatório";
    t.arraste_nes = "Arraste um arquivo .nes, por favor.";
    t.rom_entrada = "ROM de entrada: %1";
    t.nucleo_nao_encontrado_aviso =
        "AVISO: núcleo Rust (executável nes2gbc) não encontrado ao lado "
        "da GUI nem no PATH. Compile com o script em ferramentas/ ou "
        "aponte a variável NES2GBC_NUCLEO para o executável.";
    t.nucleo_nao_encontrado_erro =
        "Núcleo Rust (executável nes2gbc) não encontrado.\n"
        "Compile tudo com o script em ferramentas/ ou aponte "
        "NES2GBC_NUCLEO para o executável.";
    t.nucleo_sem_resposta =
        "AVISO: o núcleo não respondeu ao comando versao em 3 s; "
        "ele pode ser antigo ou estar travado: %1";
    t.versao_diferente =
        "AVISO: versão do núcleo diferente da GUI. Esperado nes2gbc %1, "
        "o executável respondeu: %2 (%3). Recompile tudo com o script "
        "em ferramentas/ para não misturar versões.";
    t.versao_nada = "(nada)";
    t.status_nucleo = "Núcleo: %1";
    t.status_nucleo_ausente = "Núcleo não encontrado";
    t.status_concluido = "Concluído";
    t.status_terminou_erro = "Terminou com erro";
    t.status_nucleo_nao_iniciou = "Núcleo não iniciou";
    t.status_relatorio_salvo = "Relatório salvo em %1";
    t.status_perfil = "Perfil de configuração: %1";
    t.validar_perfil_sem_arquivo =
        "Escolha um arquivo de perfil (.perfil) ou "
        "volte o perfil para Automático.";
    t.perfil_nao_existe = "O arquivo de perfil não existe mais:\n%1";
    t.rotulo_arquivo_perfil = "Arquivo de perfil: %1";
    t.dialogo_escolher_perfil = "Escolher arquivo de perfil";
    t.filtro_perfil =
        "Perfil de configuração (*.perfil);;Todos os arquivos (*)";
    t.dialogo_exportar_perfil = "Exportar perfil de configuração";
    t.filtro_perfil_exportar = "Perfil de configuração (*.perfil)";
    t.escolha_rom = "Escolha primeiro o ROM de NES (.nes).";
    t.entrada_nao_existe = "O arquivo de entrada não existe:\n%1";
    t.escolha_saida = "Escolha onde o ROM .gbc será gerado.";
    t.sobrescrever = "Já existe um arquivo em:\n%1\n\nSobrescrever?";
    t.rom_gerado = "ROM gerado:\n%1";
    t.perfil_exportado = "Perfil exportado para: %1";
    t.dialogo_rom_teste = "Onde salvar a ROM sintética de teste";
    t.filtro_nes_simples = "ROM de NES (*.nes)";
    t.dialogo_salvar_relatorio = "Salvar relatório";
    t.filtro_texto = "Texto (*.txt)";
    t.nao_consegui_escrever = "Não consegui escrever em:\n%1";
    t.operacao_em_andamento =
        "Já há uma operação em andamento; espere terminar.";
    t.nucleo_timeout =
        "[erro] o núcleo passou de 120 s e foi encerrado; "
        "a conversão pode estar travada.";
    t.nucleo_nao_iniciou_erro =
        "[erro] não consegui iniciar o núcleo (DLL, permissão "
        "ou executável inválido).";
    t.erro_codigo = "[erro] código %1";
    t.titulo_analisando = "Analisando o ROM";
    t.titulo_gerando = "Gerando o ROM .gbc";
    t.titulo_consultando_perfil = "Consultando o perfil detectado";
    t.titulo_exportando_perfil = "Exportando o perfil de configuração";
    t.titulo_gerando_teste = "Gerando ROM sintética de teste";
    t.grupo_opcoes = "Opções de apresentação";
    t.rotulo_hud = "HUD / placar:";
    t.hud_perfil = "Como o perfil manda";
    t.hud_automatico = "Automático (detectar)";
    t.hud_refluxo = "Refluxo sem esmagar (exigido)";
    t.hud_comprimida = "Faixa comprimida (etapa 11)";
    t.hud_desligado = "Sem HUD";
    t.dica_hud = "Automático detecta texto/contador e reflui sem esmagar quando provado; sem prova cai para a faixa comprimida declarando no relatório.";
    t.rotulo_paleta = "Cores / paleta:";
    t.paleta_perfil = "Como o perfil manda";
    t.paleta_viva = "Viva no LCD real (padrão, etapa 13)";
    t.paleta_fiel = "Fiel à referência NES (monitor)";
    t.paleta_legada = "Legada (etapas até a 12)";
    t.dica_paleta = "Viva compensa o LCD reflexivo do GBC: no hardware real a cor chega perto da referência NES; no emulador ela parece saturada demais. Fiel é o RGB555 mais próximo da referência, lavado no LCD real.";
    t.rotulo_resumo = "Resumo da conversão";
    t.resumo_inicial = "Analise ou gere um ROM: aqui aparecem perfil, decisões de apresentação, limites e quadros/s estimados do relatório.";
    t.grupo_rede = "Rede neural desta ROM (autotreino por perfil)";
    t.rede_explicacao =
        "O perfil desta ROM (pelo CRC) guarda corpus de traces, "
        "contraexemplos, pesos e confiança de cada frente; o treino é "
        "incremental e reaproveitado nas próximas conversões. Treino "
        "100% local neste PC: nada é enviado para fora. A rede só "
        "propõe — a porta de prova determinística decide; se a "
        "precisão de uma frente cair, ela volta ao determinístico e "
        "esta janela declara. Frente marcada liga nesta conversão; "
        "desmarcada, vale o perfil.";
    t.botao_treinar_rom = "Treinar para esta ROM";
    t.dica_treinar_rom =
        "Treina incrementalmente a rede neural no perfil desta ROM "
        "(comando rede treinar do núcleo), reaproveitando o treino "
        "anterior";
    t.botao_precisao_rede = "Ver precisão por frente";
    t.dica_precisao_rede =
        "Consulta o estado de treino e a precisão de cada frente "
        "para esta ROM (comando rede estado do núcleo)";
    t.botao_exportar_treinado = "Exportar perfil treinado…";
    t.dica_exportar_treinado =
        "Exporta o perfil treinado desta ROM junto do .perfil "
        "(configuração + estado de treino), para levar a outro PC";
    t.botao_importar_treinado = "Importar perfil treinado…";
    t.dica_importar_treinado =
        "Importa um .perfil treinado para esta ROM e passa a usá-lo "
        "como perfil selecionado";
    t.opcao_autotreino = "Treinar incrementalmente a cada conversão";
    t.dica_autotreino =
        "Depois de gerar o .gbc, treina a rede para esta ROM e "
        "guarda no perfil; se o núcleo ainda não suportar, a GUI "
        "declara e o .gbc gerado não é afetado";
    t.dica_frente_rede =
        "Liga a frente rede.%1 nesta conversão. A rede só propõe; a "
        "prova determinística decide o que entra no .gbc.";
    t.rede_sem_precisao = "precisão: —";
    t.rede_precisao = "precisão %1% (regra %2%)";
    t.rede_status_inicial =
        "Estado do treino desta ROM: ainda não consultado nesta sessão.";
    t.rede_treinado_ok =
        "Treino desta ROM atualizado e guardado no perfil (local).";
    t.rede_estado_ok = "Precisão por frente desta ROM atualizada acima.";
    t.rede_precisao_geral_nota =
        "Mostrando a precisão geral do currículo (comando rede), "
        "não a desta ROM: o núcleo ainda não reporta por ROM.";
    t.rede_nao_suportado =
        "O núcleo ainda não suporta o comando \"%1\" (autotreino por "
        "perfil, etapa 15). Nada foi treinado nem alterado; atualize "
        "o núcleo quando a frente do backend entregar. O relatório "
        "acima traz a resposta do núcleo.";
    t.rede_autotreino_falhou =
        "Autotreino após a conversão não rodou (núcleo sem suporte "
        "ainda); o .gbc gerado não foi afetado.";
    t.rede_exportado_ok = "Perfil treinado exportado para: %1";
    t.rede_importado_ok =
        "Perfil treinado importado e selecionado: %1";
    t.rede_fallback_declarado =
        "Atenção: uma frente perdeu precisão e voltou ao "
        "determinístico (declarado pelo núcleo no relatório).";
    t.titulo_treinando_rede = "Treinando a rede para esta ROM";
    t.titulo_precisao_rede = "Consultando a precisão da rede";
    t.titulo_exportando_treinado = "Exportando o perfil treinado";
    t.titulo_importando_treinado = "Importando o perfil treinado";
    t.dialogo_exportar_treinado = "Exportar perfil treinado (.perfil)";
    t.dialogo_importar_treinado = "Importar perfil treinado (.perfil)";
    t.frente_codigo_dado = "Código × dado";
    t.frente_saltos = "Saltos indiretos";
    t.frente_flags = "Flags vivas";
    t.frente_hram = "Variáveis quentes (HRAM)";
    t.frente_rotinas = "Papel das rotinas";
    t.frente_camera_hud = "Câmera e HUD";
    t.frente_audio = "Driver de áudio";
    t.frente_ilegais = "Opcodes ilegais";
    t.frente_mapper_irq = "Mapper e IRQ";
    t.frente_camera_jogador = "Câmera do jogador";
    t.frente_audio_detalhe = "Detalhe de áudio";
    t.frente_sram_bateria = "SRAM e bateria";
    t.frente_especiais = "Casos especiais";
    t.grupo_relato = "Problemas desta ROM (relatar e acompanhar)";
    t.relato_explicacao = "Viu algo errado nesta ROM no GBC ou no emulador? Relate aqui, sem sair da GUI. O relato vira dado rotulado no perfil desta ROM e entra como prioridade de treino e de correção. Tudo fica local neste PC, nada é enviado para fora, e os relatos saem junto quando você exportar o perfil (treinado).";
    t.botao_relatar = "Relatar problema nesta ROM";
    t.dica_relatar = "Abre o formulário de relato: categoria, momento/cena, descrição e foto, captura ou vídeo do hardware, se tiver";
    t.botao_problemas_conhecidos = "Ver problemas conhecidos";
    t.dica_problemas_conhecidos = "Consulta no núcleo os problemas já relatados desta ROM e o estado de cada um (comando relato listar)";
    t.rotulo_problemas_conhecidos = "Problemas conhecidos desta ROM:";
    t.relato_lista_vazia = "Nenhum problema conhecido mostrado ainda. Clique em Ver problemas conhecidos ou relate o primeiro.";
    t.relato_status_inicial = "Relatos desta ROM: ainda não consultados nesta sessão.";
    t.relato_lista_atualizada = "Problemas conhecidos desta ROM atualizados abaixo (%1).";
    t.relato_lista_vazia_nucleo = "O núcleo respondeu: nenhum problema conhecido relatado para esta ROM.";
    t.titulo_dialogo_relato = "Relatar problema nesta ROM";
    t.relato_dialogo_explicacao = "Conte o que está errado e onde acontece. O relato vira dado rotulado no perfil desta ROM, com prioridade de treino e correção, tudo local e exportável junto do perfil. Foto ou vídeo do hardware real ajuda muito a comparar com o emulador.";
    t.relato_rom_atual = "ROM: %1";
    t.rotulo_categoria_relato = "Categoria do problema:";
    t.dica_categoria_relato = "Escolha o tipo do problema; a categoria vira o rótulo do dado no perfil e direciona treino e correção";
    t.categoria_cor = "Cor errada";
    t.categoria_mapa = "Mapa / cenário errado";
    t.categoria_hud_contador = "HUD / contador / placar";
    t.categoria_grafico_buracos = "Gráfico / buracos / tiles falhando";
    t.categoria_som = "Som (falhado, lento ou errado)";
    t.categoria_lentidao = "Lentidão / quadros repetidos";
    t.categoria_controle = "Controle (atraso ou sem resposta)";
    t.categoria_progressao = "Progressão de fase (não avança, volta ao menu)";
    t.categoria_travou = "Travou / congelou";
    t.rotulo_momento_relato = "Momento / cena onde acontece:";
    t.dica_momento_relato = "Onde no jogo o problema aparece: tela, fase, trecho ou situação";
    t.exemplo_momento_relato = "Ex.: título, menu, fase 1, ao cair no buraco, fim da fase…";
    t.rotulo_descricao_relato = "Descrição do problema:";
    t.dica_descricao_relato = "Descreva com suas palavras o que acontece, o que era esperado e se acontece sempre ou às vezes";
    t.exemplo_descricao_relato = "Ex.: as cores da pista estão trocadas no GBC real; no emulador parecem certas. Acontece sempre.";
    t.rotulo_anexo_relato = "Anexo (opcional):";
    t.dica_anexo_relato = "Captura, foto ou vídeo do hardware mostrando o problema; o arquivo é referenciado no relato guardado no perfil";
    t.exemplo_anexo_relato = "Captura, foto ou vídeo do hardware (opcional)";
    t.botao_anexar_relato = "Anexar…";
    t.botao_limpar_anexo_relato = "Limpar";
    t.dialogo_anexar_relato = "Escolher captura, foto ou vídeo do problema";
    t.filtro_anexo_relato = "Imagem ou vídeo (*.png *.jpg *.jpeg *.gif *.bmp *.webp *.mp4 *.mov *.mkv *.webm);;Todos os arquivos (*)";
    t.botao_enviar_relato = "Enviar relato";
    t.botao_cancelar_relato = "Cancelar";
    t.relato_sem_descricao = "Descreva o problema antes de enviar: a descrição é o dado que direciona a correção.";
    t.relato_anexo_nao_existe = "O arquivo anexado não existe mais:\n%1";
    t.relato_enviado_ok = "Problema relatado e guardado no perfil desta ROM (local): %1. Ele entra como prioridade de treino e correção; reteste quando uma nova conversão sair.";
    t.relato_nao_suportado = "O núcleo ainda não suporta o comando \"%1\" (relato de problema, etapa 15). O relato NÃO foi salvo. Seu rascunho ficou guardado nesta janela: abra Relatar problema nesta ROM de novo para reenviar quando o núcleo atualizar. O relatório acima traz a resposta do núcleo.";
    t.relato_listar_nao_suportado = "O núcleo ainda não suporta o comando \"%1\" (relato de problema, etapa 15), então não deu para listar os problemas conhecidos. Nada foi alterado; o relatório acima traz a resposta do núcleo.";
    t.titulo_enviando_relato = "Enviando relato do problema";
    t.titulo_listando_problemas = "Consultando problemas conhecidos";
    t.estado_relatado = "relatado";
    t.estado_corrigido = "corrigido na conversão";
    t.estado_aguardando_reteste = "aguardando reteste";
    t.relato_item = "%1 — %2: %3";
    t.relato_item_sem_detalhe = "%1 — %2";
    t.botao_manual = "Manual";
    t.dica_manual = "Manual embutido da ferramenta, legível offline: converter, perfis, idiomas, rede neural, relato, tela/HUD/cor, mappers e limites, CLI, requisitos e solução de problemas (F1)";
    t.botao_sobre = "Sobre";
    t.dica_sobre = "Sobre o nes2gbc: versão, desenvolvedor, e-mail, repositório, licença GPL v3 e origem do código (Shift+F1)";
    t.titulo_dialogo_sobre = "Sobre o nes2gbc";
    t.sobre_versao = "Versão %1 · etapa %2 da máquina semântica";
    t.sobre_descricao = "Recompilador estático de NES para Game Boy Color: lê o ROM .nes fornecido pelo próprio usuário e gera um ROM .gbc (MBC5, somente GBC) com código SM83 nativo — um port do jogo, não um emulador rodando dentro do GBC. As máquinas semânticas do NES e do GBC rodam no PC, geram o intermediário e depois a ROM nativa.";
    t.sobre_desenvolvedor = "Desenvolvedor:";
    t.sobre_email = "E-mail:";
    t.sobre_repositorio = "Repositório (código-fonte):";
    t.sobre_licenca_titulo = "Licença";
    t.sobre_licenca_texto = "Software livre sob a GNU General Public License, versão 3 (GPL-3.0-only): você pode usar, estudar, modificar e redistribuir o nes2gbc; cópias e modificações distribuídas seguem sob a mesma licença, com o código-fonte correspondente, e sem nenhuma garantia. Texto completo da licença no repositório: %1 (arquivo LICENSE, também na pasta do projeto).";
    t.sobre_origem_titulo = "Origem do código";
    t.sobre_origem_texto =
        "• Código próprio do projeto: máquinas semânticas do NES e do GBC, intermediário (IR), rebaixador para SM83, perfis de configuração e verificação diferencial.\n"
        "• Núcleo em Rust puro, sem dependências externas: só os crates do próprio workspace, nenhum crate de terceiros.\n"
        "• Interface gráfica em Qt 6 (Widgets), chamando o núcleo Rust ao lado dela.\n"
        "• Rede neural própria, local no PC (crate rede_neural, também sem dependências): ela propõe, a prova determinística dispõe, e o treino nunca sai da máquina.\n"
        "• NESdev Wiki e Pan Docs são referências de hardware consultadas para entender NES e GBC — referência, não código copiado.\n"
        "• PyBoy e FCEUX são só ferramentas de teste e validação fora do produto: não acompanham o nes2gbc nem entram na ROM gerada.";
    t.sobre_aviso_roms = "Aviso: a licença GPL v3 cobre o conversor (este programa), não os ROMs do usuário. Nenhum ROM de jogo é distribuído com o nes2gbc, e a licença não concede nenhum direito sobre os jogos convertidos — use ROMs que você tem o direito de usar.";
    t.botao_fechar = "Fechar";
    t.titulo_dialogo_manual = "Manual do nes2gbc";
    t.manual_introducao = "Manual embutido do nes2gbc %1 (etapa %2), legível offline, sem internet. É um resumo sincronizado com a documentação do projeto (pasta docs/); o relatório de cada conversão continua sendo a verdade daquela ROM — cobertura, decisões e limites declarados em número.";
    t.manual_secoes = "Seções do manual";
    t.rotulo_busca_manual = "Buscar no manual:";
    t.dica_busca_manual = "Palavra ou trecho (Enter busca o próximo)";
    t.botao_buscar_manual = "Buscar";
    t.manual_busca_nao_encontrada = "Não encontrei esse trecho no manual.";
    t.manual_converter_titulo = "1. Como converter, passo a passo";
    t.manual_converter_texto =
        "1) Escolha o ROM de NES (.nes) no botão Procurar ou arrastando o arquivo para a janela, e confira onde o ROM .gbc vai sair (a saída é sugerida a partir da entrada; dá para trocar).\n"
        "2) Clique em Analisar (F5) antes de gerar: o relatório mostra mapper, descoberta de código, cobertura em número e o veredito de risco. Salto indireto não resolvido e cobertura baixa aparecem ali, não depois.\n"
        "3) Confira o perfil de configuração e as opções de apresentação (HUD e paleta). No padrão, perfil Automático e apresentação como o perfil manda.\n"
        "4) Clique em Gerar ROM .gbc (Ctrl+Enter). Se já existir um arquivo na saída, a GUI pergunta antes de sobrescrever.\n"
        "5) Leia o resumo e o relatório até o fim: perfil aplicado com a origem de cada decisão, limites declarados e veredito. Gerar o arquivo não promete jogo perfeito — veredito COM RISCO não é sucesso silencioso.\n"
        "6) Teste o .gbc num emulador de GBC e, se puder, no hardware real. O gerado é MBC5, somente GBC, com código SM83 nativo: é um port, não um emulador dentro do GBC.\n"
        "Extras: o botão de ROM sintética de teste exercita a ferramenta sem ROM de jogo; Salvar relatório (Ctrl+S) guarda o relatório em texto para anexar a um relato ou comparar conversões.";
    t.manual_perfis_titulo = "2. Perfis de configuração";
    t.manual_perfis_texto =
        "Um perfil é o conjunto de decisões de conversão que variam por ROM (espelhamento, política de tela, HUD, paleta, tick de som, tetos de desempenho, rede neural), cada uma um dado nomeado com origem declarada. O perfil é resolvido no PC: nada dele é interpretado na ROM gerada, então perfil não custa desempenho no GBC.\n"
        "Precedência, da menor para a maior: padrão genérico → perfil do mapper → perfil do jogo (identificado pelo CRC32 de PRG+CHR) → perfil escolhido na GUI/CLI → ajustes manuais. Cada camada só declara o que muda; o resto herda.\n"
        "No seletor: Automático (padrão) detecta pelo ROM e não força nada; Genérico pula as camadas de mapper e de jogo (teste do tipo e se não houvesse exceção?); dá para forçar um perfil por mapper ou de jogo conhecido, ou usar um arquivo .perfil seu. Hoje o perfil de jogo embutido é o do Antarctic Adventure, que força espelhamento vertical porque a placa discorda do cabeçalho da tradução — dado declarado, não exceção escondida.\n"
        "Ver perfil detectado mostra cada decisão com a camada de onde veio. Exportar perfil grava o resolvido como .perfil editável (texto simples, uma decisão por linha, chave = valor; arquivo parcial é válido e herda o resto). Fluxo para jogo novo: ver o detectado → exportar → editar → converter com o arquivo → o .perfil vira a receita reproduzível daquela conversão.\n"
        "Chaves principais: espelhamento, tela.politica, apresentacao.hud, apresentacao.paleta, som.tick_desacoplado, desempenho.rede_neural e rede.<frente>, descoberta.quadros_trace, limite (texto livre, repetível). Erro de perfil é claro e para a conversão — chave desconhecida, valor inválido ou fora da faixa, com número da linha no arquivo; nada é ignorado em silêncio.";
    t.manual_idiomas_titulo = "3. Idiomas";
    t.manual_idiomas_texto =
        "Português é o idioma principal e o padrão; inglês e espanhol são selecionáveis no seletor no topo da janela. A troca é imediata, sem reiniciar, e a preferência fica lembrada entre execuções. Os nomes dos idiomas aparecem sempre na própria língua (Português / English / Español).\n"
        "Com inglês ou espanhol, a GUI passa --idioma en/es ao núcleo: ajuda, comando perfil e erros de uso respondem nesse idioma. O relatório de conversão do núcleo pode continuar em português enquanto a CLI não traduzir tudo — a GUI não tenta traduzir a saída do núcleo, e números, chaves e nomes de comando são os mesmos nos três idiomas.\n"
        "As chaves do arquivo .perfil e os comandos da CLI ficam sempre em português sem acento (espelhamento, apresentacao.hud, construir, analisar), qualquer que seja o idioma da interface: é o formato do arquivo e do comando, não texto de tela.";
    t.manual_rede_titulo = "4. Rede neural e treino por perfil (autotreino)";
    t.manual_rede_texto =
        "A rede neural é própria do projeto, roda 100% local neste PC e nada do treino sai da máquina. Regra dura em todas as frentes: a rede propõe, a prova determinística dispõe — nenhuma proposta entra na ROM sem passar pela porta de prova, e abaixo do limiar de confiança a decisão cai na regra determinística.\n"
        "São 13 frentes ligáveis no painel (código×dado, saltos indiretos, flags vivas, variáveis quentes/HRAM, papel das rotinas, câmera e HUD, driver de áudio, opcodes ilegais, mapper e IRQ, câmera do jogador, detalhe de áudio, SRAM e bateria, casos especiais), todas desligadas por padrão no perfil: ligar é decisão sua, e frente marcada liga nesta conversão; desmarcada, vale o perfil. Classificar não é materializar: algumas frentes são triagem medida enquanto o recurso correspondente (MMC3/IRQ, câmera do jogador, DMC) ainda não existe no gerador, e ligar uma frente nova nunca recusa a conversão.\n"
        "Treinar para esta ROM treina incrementalmente no perfil da ROM (pelo CRC): o estado mora no arquivo companheiro do perfil (.perfil.rede, ou <rom>.perfil.rede ao lado da ROM), com corpus de traces, contraexemplos, pesos, precisão/regra/confiança por frente e os relatos de problema. Ver precisão por frente mostra os números daquela ROM; se a precisão de uma frente cair abaixo da regra determinística, ela desliga, volta ao determinístico e a janela declara.\n"
        "Treinar incrementalmente a cada conversão (autotreino) roda uma rodada de treino depois de gerar o .gbc e guarda no perfil; o .gbc gerado não é afetado se o treino falhar. Exportar/importar perfil treinado leva configuração + estado de treino para outro PC; importar valida CRC e versão e recusa estado de outra ROM.\n"
        "Honestidade: precisão medida em corpus sintético ou no trace da própria ROM não prova acerto em ROM comercial arbitrária — o jogo de referência fora do treino é bem mais difícil que as sintéticas. É por isso que as frentes nascem desligadas e a prova determinística continua obrigatória.";
    t.manual_relato_titulo = "5. Relatar problema e reconverter";
    t.manual_relato_texto =
        "Viu algo errado no GBC ou no emulador? Relatar problema nesta ROM (Ctrl+R) abre o formulário: categoria (cor, mapa, HUD/contador, gráfico/buracos, som, lentidão, controle, progressão de fase, travou), momento/cena onde acontece, descrição livre e anexo opcional (captura, foto ou vídeo do hardware — vídeo do aparelho real é a melhor evidência, porque o emulador já escondeu defeito que o hardware mostrou).\n"
        "O relato fica guardado localmente no perfil desta ROM (pelo CRC), exportável junto do perfil treinado, e entra como dado rotulado: contraexemplo e prioridade de treino da frente correspondente e de correção. Ver problemas conhecidos lista o que já foi relatado e o estado de cada um: relatado, corrigido na conversão ou aguardando reteste.\n"
        "Reconversão: depois de relatar, treinar ou ajustar o perfil, gere o .gbc de novo e reteste a mesma cena. O relatório da conversão seguinte lista os problemas conhecidos ainda não confirmados. Se corrigiu, o estado avança para aguardando reteste até você confirmar no aparelho; se persiste, relate de novo com o momento exato — relato não corrige sozinho na hora nem promete correção, ele direciona onde olhar.";
    t.manual_tela_titulo = "6. Tela, HUD e cor (políticas de apresentação)";
    t.manual_tela_texto =
        "O problema geométrico não tem solução sem perda: o NES desenha 256×240 e o GBC mostra 160×144. Cortar, comprimir faixa e mover o HUD para a camada Window são políticas diferentes, com perdas declaradas — o relatório diz qual está em uso.\n"
        "HUD/placar: Como o perfil manda usa a decisão do perfil. Automático detecta texto/contador e reflui sem esmagar quando provado; sem prova, cai para a faixa comprimida declarando no relatório. Refluxo sem esmagar (exigido) recusa a conversão se não houver prova, em vez de fingir. Faixa comprimida leva as linhas de texto do topo para a camada Window comprimindo 28→20 colunas ao descartar colunas vazias: placar e campos legíveis, ao preço declarado de logo sem espaço entre palavras e REST/SPEED apertados. Sem HUD desliga a faixa.\n"
        "Cores/paleta: Viva no LCD real (padrão) pré-compensa o LCD reflexivo do GBC, então no hardware a cor chega perto da referência do NES — no emulador ela parece saturada demais, e isso é esperado. Fiel à referência é o RGB555 mais próximo da referência, bom para monitor e lavado no LCD real. Legada é a tabela antiga, das etapas até a 12, só para comparar. Ênfase de cor e modo cinza do registrador $2001 são tratados de forma genérica.\n"
        "Perdas que continuam sendo política, não defeito escondido: céu e laterais cortados na janela da cena, sprites 64 do NES → 40 do GBC (10 por linha). A política de tela implementada e medida é a faixa na Window; corte direto e câmera seguindo o jogador existem no formato do perfil como políticas futuras e pedir uma delas hoje é erro claro, nunca queda silenciosa para outra.";
    t.manual_mappers_titulo = "7. Mappers suportados e limites honestos";
    t.manual_mappers_texto =
        "Gerando .gbc pelo caminho semântico hoje: mapper 0/NROM (PRG de 16 ou 32 KiB), mapper 2/UxROM (PRG de 32–256 KiB, somente CHR RAM) e mapper 3/CNROM (PRG de 16/32 KiB, CHR ROM de 16–64 KiB). UxROM e CNROM foram provados com ROMs sintéticas próprias (diferencial, emulador externo, soak) — nenhum jogo comercial desses mappers foi convertido ainda, e jogo real pode exercitar caminhos que a sintética não exercita.\n"
        "Mapper 1/MMC1 está parcial: oráculo, descoberta e IR provados com ROM sintética, mas o .gbc do MMC1 ainda não é gerado e o pedido é recusado com erro claro. MMC3 (IRQ de varredura) ainda não. Qualquer lista maior que 0, 2 e 3 gerando e 1 em oráculo/IR está errada.\n"
        "Cada jogo sai com cobertura declarada em número. Descoberta de código é indecidível no geral: qualquer ROM perfeito não é promessa deste projeto, e salto para código não descoberto nem executado no roteiro do oráculo para numa armadilha visível — nunca executa lixo em silêncio, mas também não joga.\n"
        "Sem precisão de ciclos do NES: temporização por quadro/efeito, sprite 0 aproximado. Som convertido canal a canal, com envelope/length aproximados, sem DMC e sem sweep. No jogo de referência (Antarctic Adventure), a partida mediu 60,43 quadros de lógica/s no emulador pelo método reproduzível (etapa 15; 600 quadros de lógica em 593 quadros GBC); a prova final continua sendo o hardware real, e a validação em SameBoy/BGB segue pendente. Nenhuma versão é declarada 100% funcional.";
    t.manual_cli_titulo = "8. Comandos da linha de comando (CLI)";
    t.manual_cli_texto =
        "A GUI chama o núcleo Rust (executável nes2gbc ao lado dela); pelo terminal é o mesmo núcleo. No Windows, troque nes2gbc por .\\nes2gbc.exe (ou .\\target\\release\\nes2gbc.exe na pasta do projeto).\n"
        "nes2gbc versao — versão do núcleo (a GUI confere se é a mesma dela).\n"
        "nes2gbc ajuda [--idioma en|es] — ajuda do núcleo.\n"
        "nes2gbc analisar jogo.nes [--detalhes] — parser, descoberta, cobertura e veredito de risco.\n"
        "nes2gbc construir jogo.nes jogo.gbc --semantica [--perfil nome|arquivo.perfil] [--ajuste chave=valor]... [--sobrescrever] — o caminho atual de conversão (é o que a GUI usa). Sem --semantica roda o tradutor antigo opcode a opcode, só mapper 0, mantido para comparação.\n"
        "nes2gbc perfil jogo.nes [--perfil ...] [--ajuste chave=valor]... — perfil detectado/resolvido com a origem de cada decisão.\n"
        "nes2gbc perfil exportar jogo.nes jogo.perfil — grava o perfil resolvido como .perfil editável.\n"
        "nes2gbc explicar jogo.nes $C000 — o que um endereço é (código, dado, tabela) e como entra na conversão.\n"
        "nes2gbc rede — precisão geral das frentes; rede treinar|estado jogo.nes [--perfil arquivo.perfil], rede exportar|importar jogo.nes arquivo.perfil, rede frente jogo.nes <frente> sim|nao — autotreino por perfil.\n"
        "nes2gbc relato registrar jogo.nes --categoria <chave> --descricao <texto> [--momento <texto>] [--anexo <arquivo>] [--perfil ...]; relato listar jogo.nes; relato estado jogo.nes <id> relatado|corrigido|aguardando_reteste|confirmado|persiste.\n"
        "nes2gbc gerar-rom-teste[-uxrom|-cnrom|-mmc1] teste.nes — ROMs sintéticas próprias, para exercitar a ferramenta sem ROM de jogo.";
    t.manual_requisitos_titulo = "9. Requisitos";
    t.manual_requisitos_texto =
        "Para usar: a GUI e o núcleo Rust da mesma versão, lado a lado (pasta dist/), um ROM .nes seu e uma pasta de saída gravável. Não precisa de internet: conversão, treino da rede, relatos e este manual são locais; só os links do Sobre abrem o navegador se você clicar. Para testar o resultado: emulador de Game Boy Color ou GBC real com flashcart — o .gbc gerado é MBC5 e somente GBC, não roda em Game Boy clássico.\n"
        "Para compilar do código-fonte: Rust estável, Qt 6 (Widgets), CMake 3.21 ou mais novo e compilador C++17. O núcleo Rust não tem dependências externas, então cargo build não precisa de rede. No Windows, feche a GUI antes de recompilar (executável aberto trava a pasta dist/) e rode o script ferramentas/compilar-tudo.ps1, informando o prefixo do Qt se preciso; no Linux, ferramentas/compilar-tudo.sh (no Debian/Ubuntu, também libgl1-mesa-dev e libxkbcommon-dev). Os scripts testam e compilam núcleo e GUI, montam a dist/ e param na hora em qualquer falha — nunca publicam executável velho achando que deu certo.";
    t.manual_problemas_titulo = "10. Solução de problemas comuns";
    t.manual_problemas_texto =
        "• Núcleo não encontrado ou versão diferente da GUI: não misture executáveis de compilações diferentes. Recompile tudo pelo script de ferramentas/ e use GUI + núcleo juntos da mesma dist/; nes2gbc versao confere a versão do núcleo.\n"
        "• Mapper recusado (inclusive MMC1 sem .gbc): é o limite declarado da seção 7, não erro do seu ROM. Analisar mostra o que foi detectado; forçar outro perfil de mapper não muda a placa do jogo.\n"
        "• Veredito COM RISCO ou cobertura baixa: leia o relatório com detalhes, considere descoberta.quadros_trace maior no perfil (mais do jogo no roteiro do oráculo, ao custo de tempo de conversão) e relate a cena onde quebra.\n"
        "• HUD sumiu, placar apertado ou tela cortada: experimente HUD Automático ou Refluxo; faixa comprimida aperta logo e REST/SPEED por política declarada. Foto ou vídeo do hardware real no relato ajuda mais que captura de emulador.\n"
        "• Cores saturadas no emulador ou lavadas no aparelho: paleta Viva é feita para o LCD real e satura no monitor; Fiel é para monitor e lava no LCD. Compare no mesmo meio em que você joga.\n"
        "• Som com andamento ou envelope estranho: envelope/length são aproximações e não há DMC/sweep; relate com categoria som e o momento. Lentidão ou atraso de controle: relate com categoria e cena — ligar frentes da rede não promete velocidade, quem decide é a prova determinística.\n"
        "• Saída já existe ou não grava: confirme a sobrescrita, confira se a pasta é gravável e feche emulador/flashcart que esteja usando o arquivo. No Windows, recompilar com a GUI aberta trava a dist/: feche a GUI antes.\n"
        "• Flashcart: gere com nome curto e simples (ex.: ANTARCTIC.GBC), copie para a raiz do microSD em FAT32 e espere a primeira gravação na flash (no GB Pro+ REV.H, ~14–22 s). Não atualize o firmware desse cartucho: nesse modelo ele é congelado de fábrica e tentar atualizar pode matar o cartucho.\n"
        "• Rede/relato dizendo que o núcleo não suporta o comando: GUI e núcleo estão desencontrados — atualize os dois juntos pela mesma compilação. No relato, seu rascunho fica guardado na janela para reenviar.";
    t.atalhos = "Atalhos: Ctrl+O abrir ROM · F5 analisar · Ctrl+Enter gerar .gbc · Ctrl+T treinar rede desta ROM · Ctrl+R relatar problema nesta ROM · Ctrl+S salvar relatório · F1 manual · Shift+F1 sobre";

    return t;
}

TextosGui textos_ingles() {
    TextosGui t;
    t.boas_vindas =
        "Welcome to nes2gbc. Choose a NES ROM (.nes), check where the "
        "Game Boy Color ROM (.gbc) will be written and click Analyze ROM "
        "or Generate .gbc ROM.\n"
        "You can also drag the .nes file onto this window. "
        "In this version (%1): mapper 0 (NROM), 2 (UxROM) and 3 "
        "(CNROM) through the semantic path; MMC1 still has no .gbc. "
        "The Automatic configuration profile detects from the ROM; you "
        "can force a profile, use a .perfil file, view the detected "
        "profile and export it. "
        "The Neural network for this ROM panel trains the network in the game profile, locally. Generating does not promise a perfect game: read the report.";
    t.idioma_alterado =
        "Interface language: English. The core report remains in "
        "Portuguese for now (the GUI passes --idioma en to the core).";
    t.rotulo_idioma = "Language:";
    t.subtitulo =
        "Static NES to Game Boy Color recompiler — "
        "the ROM goes in, the .gbc comes out.";
    t.etapas =
        "Steps:  %1 .nes input   %2 Analysis and discovery (M0/M1)   "
        "%3 IR (M2)   %4 SM83 backend + runtime (M3)   "
        "%5 Video/joypad (M4)   %6 .gbc output";
    t.grupo_entrada_saida = "Input and output";
    t.rotulo_entrada = "NES ROM (input):";
    t.dica_entrada = "Path of the .nes file";
    t.rotulo_saida = ".gbc ROM (output):";
    t.dica_saida = "Where the Game Boy Color ROM will be generated";
    t.procurar = "Browse…";
    t.dialogo_escolher_nes = "Choose NES ROM";
    t.filtro_nes = "NES ROM (*.nes);;All files (*)";
    t.dialogo_onde_gerar = "Where to generate the .gbc ROM";
    t.filtro_gbc = "Game Boy Color ROM (*.gbc)";
    t.opcao_detalhes = "Detailed report (functions, blocks and instructions)";
    t.rotulo_perfil = "Configuration profile:";
    t.perfil_automatico = "Automatic (default)";
    t.perfil_generico = "Generic";
    t.perfil_arquivo = "Profile file…";
    t.dica_combo_perfil =
        "Automatic detects the profile from the ROM (mapper and known "
        "game), the same as running with no profile. Choose a profile "
        "to force the configuration, or a .perfil file exported "
        "earlier.";
    t.dica_procurar_perfil = "Choose another .perfil file";
    t.botao_ver_perfil = "View detected profile";
    t.dica_ver_perfil =
        "Shows in the report the detected profile and where each "
        "decision came from, with the selected profile already applied";
    t.botao_exportar_perfil = "Export profile…";
    t.dica_exportar_perfil =
        "Saves the detected profile for this ROM to a .perfil file, "
        "to edit and reuse later";
    t.botao_analisar = "Analyze ROM";
    t.botao_gerar = "Generate .gbc ROM";
    t.botao_teste = "Generate synthetic test ROM…";
    t.botao_salvar = "Save report…";
    t.rotulo_relatorio = "Report";
    t.arraste_nes = "Please drag a .nes file.";
    t.rom_entrada = "Input ROM: %1";
    t.nucleo_nao_encontrado_aviso =
        "WARNING: Rust core (nes2gbc executable) not found next to the "
        "GUI or on the PATH. Build with the script in ferramentas/ or "
        "point the NES2GBC_NUCLEO variable at the executable.";
    t.nucleo_nao_encontrado_erro =
        "Rust core (nes2gbc executable) not found.\n"
        "Build everything with the script in ferramentas/ or point "
        "NES2GBC_NUCLEO at the executable.";
    t.nucleo_sem_resposta =
        "WARNING: the core did not answer the versao command within "
        "3 s; it may be old or stuck: %1";
    t.versao_diferente =
        "WARNING: core version differs from the GUI. Expected nes2gbc "
        "%1, the executable answered: %2 (%3). Rebuild everything with "
        "the script in ferramentas/ so versions do not get mixed.";
    t.versao_nada = "(nothing)";
    t.status_nucleo = "Core: %1";
    t.status_nucleo_ausente = "Core not found";
    t.status_concluido = "Done";
    t.status_terminou_erro = "Finished with an error";
    t.status_nucleo_nao_iniciou = "Core did not start";
    t.status_relatorio_salvo = "Report saved to %1";
    t.status_perfil = "Configuration profile: %1";
    t.validar_perfil_sem_arquivo =
        "Choose a profile file (.perfil) or set the profile back to "
        "Automatic.";
    t.perfil_nao_existe = "The profile file no longer exists:\n%1";
    t.rotulo_arquivo_perfil = "Profile file: %1";
    t.dialogo_escolher_perfil = "Choose profile file";
    t.filtro_perfil = "Configuration profile (*.perfil);;All files (*)";
    t.dialogo_exportar_perfil = "Export configuration profile";
    t.filtro_perfil_exportar = "Configuration profile (*.perfil)";
    t.escolha_rom = "Choose the NES ROM (.nes) first.";
    t.entrada_nao_existe = "The input file does not exist:\n%1";
    t.escolha_saida = "Choose where the .gbc ROM will be generated.";
    t.sobrescrever = "A file already exists at:\n%1\n\nOverwrite it?";
    t.rom_gerado = "ROM generated:\n%1";
    t.perfil_exportado = "Profile exported to: %1";
    t.dialogo_rom_teste = "Where to save the synthetic test ROM";
    t.filtro_nes_simples = "NES ROM (*.nes)";
    t.dialogo_salvar_relatorio = "Save report";
    t.filtro_texto = "Text (*.txt)";
    t.nao_consegui_escrever = "Could not write to:\n%1";
    t.operacao_em_andamento =
        "An operation is already running; please wait for it to finish.";
    t.nucleo_timeout =
        "[error] the core ran past 120 s and was killed; "
        "the conversion may be stuck.";
    t.nucleo_nao_iniciou_erro =
        "[error] could not start the core (DLL, permission "
        "or invalid executable).";
    t.erro_codigo = "[error] code %1";
    t.titulo_analisando = "Analyzing the ROM";
    t.titulo_gerando = "Generating the .gbc ROM";
    t.titulo_consultando_perfil = "Looking up the detected profile";
    t.titulo_exportando_perfil = "Exporting the configuration profile";
    t.titulo_gerando_teste = "Generating synthetic test ROM";
    t.grupo_opcoes = "Presentation options";
    t.rotulo_hud = "HUD / score:";
    t.hud_perfil = "As the profile says";
    t.hud_automatico = "Automatic (detect)";
    t.hud_refluxo = "Reflow without squashing (required)";
    t.hud_comprimida = "Compressed strip (stage 11)";
    t.hud_desligado = "No HUD";
    t.dica_hud = "Automatic detects text/counters and reflows without squashing when proven; without proof it falls back to the compressed strip, declared in the report.";
    t.rotulo_paleta = "Colors / palette:";
    t.paleta_perfil = "As the profile says";
    t.paleta_viva = "Vivid on the real LCD (default, stage 13)";
    t.paleta_fiel = "Faithful to the NES reference (monitor)";
    t.paleta_legada = "Legacy (stages up to 12)";
    t.dica_paleta = "Vivid pre-compensates the GBC reflective LCD: on real hardware the color lands near the NES reference; in an emulator it looks oversaturated. Faithful is the closest RGB555 to the reference, washed out on the real LCD.";
    t.rotulo_resumo = "Conversion summary";
    t.resumo_inicial = "Analyze or generate a ROM: profile, presentation decisions, limits and estimated frames/s from the report appear here.";
    t.grupo_rede = "Neural network for this ROM (per-profile self-training)";
    t.rede_explicacao =
        "This ROM's profile (by CRC) stores the trace corpus, "
        "counterexamples, weights and confidence of each front; "
        "training is incremental and reused by later conversions. "
        "Training is 100% local on this PC: nothing is sent out. The "
        "network only proposes — the deterministic proof gate "
        "decides; if a front's accuracy drops, it falls back to the "
        "deterministic path and this window declares it. A checked "
        "front is on for this conversion; unchecked, the profile "
        "decides.";
    t.botao_treinar_rom = "Train for this ROM";
    t.dica_treinar_rom =
        "Incrementally trains the neural network in this ROM's "
        "profile (core command rede treinar), reusing earlier training";
    t.botao_precisao_rede = "View accuracy per front";
    t.dica_precisao_rede =
        "Queries the training state and each front's accuracy for "
        "this ROM (core command rede estado)";
    t.botao_exportar_treinado = "Export trained profile…";
    t.dica_exportar_treinado =
        "Exports this ROM's trained profile together with the "
        ".perfil (configuration + training state), to take to "
        "another PC";
    t.botao_importar_treinado = "Import trained profile…";
    t.dica_importar_treinado =
        "Imports a trained .perfil for this ROM and selects it as "
        "the active profile";
    t.opcao_autotreino = "Train incrementally on every conversion";
    t.dica_autotreino =
        "After generating the .gbc, trains the network for this ROM "
        "and stores it in the profile; if the core does not support "
        "it yet, the GUI declares it and the generated .gbc is "
        "unaffected";
    t.dica_frente_rede =
        "Turns the rede.%1 front on for this conversion. The "
        "network only proposes; the deterministic proof decides "
        "what goes into the .gbc.";
    t.rede_sem_precisao = "accuracy: —";
    t.rede_precisao = "accuracy %1% (rule %2%)";
    t.rede_status_inicial =
        "Training state for this ROM: not queried yet in this session.";
    t.rede_treinado_ok =
        "Training for this ROM updated and stored in the profile (local).";
    t.rede_estado_ok = "Per-front accuracy for this ROM updated above.";
    t.rede_precisao_geral_nota =
        "Showing the curriculum's general accuracy (rede command), "
        "not this ROM's: the core does not report per ROM yet.";
    t.rede_nao_suportado =
        "The core does not support the \"%1\" command yet "
        "(per-profile self-training, stage 15). Nothing was trained "
        "or changed; update the core when the backend front lands. "
        "The report above shows the core's answer.";
    t.rede_autotreino_falhou =
        "Self-training after the conversion did not run (core "
        "without support yet); the generated .gbc was not affected.";
    t.rede_exportado_ok = "Trained profile exported to: %1";
    t.rede_importado_ok = "Trained profile imported and selected: %1";
    t.rede_fallback_declarado =
        "Attention: a front lost accuracy and fell back to the "
        "deterministic path (declared by the core in the report).";
    t.titulo_treinando_rede = "Training the network for this ROM";
    t.titulo_precisao_rede = "Querying network accuracy";
    t.titulo_exportando_treinado = "Exporting the trained profile";
    t.titulo_importando_treinado = "Importing the trained profile";
    t.dialogo_exportar_treinado = "Export trained profile (.perfil)";
    t.dialogo_importar_treinado = "Import trained profile (.perfil)";
    t.frente_codigo_dado = "Code vs data";
    t.frente_saltos = "Indirect jumps";
    t.frente_flags = "Live flags";
    t.frente_hram = "Hot variables (HRAM)";
    t.frente_rotinas = "Routine roles";
    t.frente_camera_hud = "Camera and HUD";
    t.frente_audio = "Audio driver";
    t.frente_ilegais = "Illegal opcodes";
    t.frente_mapper_irq = "Mapper and IRQ";
    t.frente_camera_jogador = "Player camera";
    t.frente_audio_detalhe = "Audio detail";
    t.frente_sram_bateria = "SRAM and battery";
    t.frente_especiais = "Special cases";
    t.grupo_relato = "Problems in this ROM (report and track)";
    t.relato_explicacao = "Saw something wrong with this ROM on the GBC or in an emulator? Report it here, without leaving the GUI. The report becomes labeled data in this ROM's profile and a training and fixing priority. Everything stays local on this PC, nothing is sent out, and reports travel along when you export the (trained) profile.";
    t.botao_relatar = "Report a problem in this ROM";
    t.dica_relatar = "Opens the report form: category, moment/scene, description and a photo, screenshot or hardware video, if you have one";
    t.botao_problemas_conhecidos = "View known problems";
    t.dica_problemas_conhecidos = "Asks the core for this ROM's already reported problems and each one's state (relato listar command)";
    t.rotulo_problemas_conhecidos = "Known problems in this ROM:";
    t.relato_lista_vazia = "No known problem shown yet. Click View known problems or report the first one.";
    t.relato_status_inicial = "Reports for this ROM: not queried yet in this session.";
    t.relato_lista_atualizada = "Known problems in this ROM updated below (%1).";
    t.relato_lista_vazia_nucleo = "The core answered: no known problem reported for this ROM.";
    t.titulo_dialogo_relato = "Report a problem in this ROM";
    t.relato_dialogo_explicacao = "Tell what is wrong and where it happens. The report becomes labeled data in this ROM's profile, with training and fixing priority, all local and exportable with the profile. A photo or video of the real hardware helps a lot when comparing with an emulator.";
    t.relato_rom_atual = "ROM: %1";
    t.rotulo_categoria_relato = "Problem category:";
    t.dica_categoria_relato = "Pick the problem type; the category becomes the data label in the profile and directs training and fixing";
    t.categoria_cor = "Wrong colors";
    t.categoria_mapa = "Wrong map / scenery";
    t.categoria_hud_contador = "HUD / counter / score";
    t.categoria_grafico_buracos = "Graphics / holes / broken tiles";
    t.categoria_som = "Sound (broken, slow or wrong)";
    t.categoria_lentidao = "Slowness / repeated frames";
    t.categoria_controle = "Controls (lag or no response)";
    t.categoria_progressao = "Stage progression (does not advance, back to menu)";
    t.categoria_travou = "Froze / hung";
    t.rotulo_momento_relato = "Moment / scene where it happens:";
    t.dica_momento_relato = "Where in the game the problem shows up: screen, stage, stretch or situation";
    t.exemplo_momento_relato = "E.g.: title, menu, stage 1, when falling into a hole, end of stage…";
    t.rotulo_descricao_relato = "Problem description:";
    t.dica_descricao_relato = "Describe in your own words what happens, what was expected and whether it happens always or sometimes";
    t.exemplo_descricao_relato = "E.g.: the track colors are swapped on the real GBC; in the emulator they look right. It happens every time.";
    t.rotulo_anexo_relato = "Attachment (optional):";
    t.dica_anexo_relato = "Screenshot, photo or hardware video showing the problem; the file is referenced in the report stored in the profile";
    t.exemplo_anexo_relato = "Screenshot, photo or hardware video (optional)";
    t.botao_anexar_relato = "Attach…";
    t.botao_limpar_anexo_relato = "Clear";
    t.dialogo_anexar_relato = "Choose a screenshot, photo or video of the problem";
    t.filtro_anexo_relato = "Image or video (*.png *.jpg *.jpeg *.gif *.bmp *.webp *.mp4 *.mov *.mkv *.webm);;All files (*)";
    t.botao_enviar_relato = "Send report";
    t.botao_cancelar_relato = "Cancel";
    t.relato_sem_descricao = "Describe the problem before sending: the description is the data that directs the fix.";
    t.relato_anexo_nao_existe = "The attached file no longer exists:\n%1";
    t.relato_enviado_ok = "Problem reported and stored in this ROM's profile (local): %1. It becomes a training and fixing priority; retest when a new conversion comes out.";
    t.relato_nao_suportado = "The core does not support the \"%1\" command yet (problem reporting, stage 15). The report was NOT saved. Your draft is kept in this window: open Report a problem in this ROM again to resend once the core is updated. The report above shows the core's answer.";
    t.relato_listar_nao_suportado = "The core does not support the \"%1\" command yet (problem reporting, stage 15), so known problems could not be listed. Nothing was changed; the report above shows the core's answer.";
    t.titulo_enviando_relato = "Sending problem report";
    t.titulo_listando_problemas = "Querying known problems";
    t.estado_relatado = "reported";
    t.estado_corrigido = "fixed in the conversion";
    t.estado_aguardando_reteste = "awaiting retest";
    t.relato_item = "%1 — %2: %3";
    t.relato_item_sem_detalhe = "%1 — %2";
    t.botao_manual = "Manual";
    t.dica_manual = "Built-in manual for the tool, readable offline: converting, profiles, languages, neural network, problem reports, screen/HUD/color, mappers and limits, CLI, requirements and troubleshooting (F1)";
    t.botao_sobre = "About";
    t.dica_sobre = "About nes2gbc: version, developer, e-mail, repository, GPL v3 license and where the code comes from (Shift+F1)";
    t.titulo_dialogo_sobre = "About nes2gbc";
    t.sobre_versao = "Version %1 · stage %2 of the semantic machine";
    t.sobre_descricao = "Static NES to Game Boy Color recompiler: it reads the .nes ROM supplied by the user and generates a .gbc ROM (MBC5, GBC only) with native SM83 code — a port of the game, not an emulator running inside the GBC. The NES and GBC semantic machines run on the PC, generate the intermediate, and then the native ROM.";
    t.sobre_desenvolvedor = "Developer:";
    t.sobre_email = "E-mail:";
    t.sobre_repositorio = "Repository (source code):";
    t.sobre_licenca_titulo = "License";
    t.sobre_licenca_texto = "Free software under the GNU General Public License, version 3 (GPL-3.0-only): you may use, study, modify and redistribute nes2gbc; distributed copies and modifications stay under the same license, with the corresponding source code, and with no warranty. Full license text in the repository: %1 (the LICENSE file, also in the project folder).";
    t.sobre_origem_titulo = "Where the code comes from";
    t.sobre_origem_texto =
        "• The project's own code: NES and GBC semantic machines, intermediate (IR), SM83 lowerer, configuration profiles and differential verification.\n"
        "• Core in pure Rust, with no external dependencies: only the workspace's own crates, no third-party crates.\n"
        "• Graphical interface in Qt 6 (Widgets), calling the Rust core beside it.\n"
        "• Its own neural network, local on the PC (rede_neural crate, also dependency-free): it proposes, the deterministic proof decides, and training never leaves the machine.\n"
        "• NESdev Wiki and Pan Docs are hardware references consulted to understand the NES and the GBC — reference, not copied code.\n"
        "• PyBoy and FCEUX are only testing and validation tools outside the product: they do not ship with nes2gbc and do not enter the generated ROM.";
    t.sobre_aviso_roms = "Notice: the GPL v3 license covers the converter (this program), not the user's ROMs. No game ROM is distributed with nes2gbc, and the license grants no rights over converted games — use ROMs you have the right to use.";
    t.botao_fechar = "Close";
    t.titulo_dialogo_manual = "nes2gbc manual";
    t.manual_introducao = "Built-in manual for nes2gbc %1 (stage %2), readable offline, with no internet. It is a summary kept in sync with the project documentation (docs/ folder); each conversion report remains the truth for that ROM — coverage, decisions and limits declared in numbers.";
    t.manual_secoes = "Manual sections";
    t.rotulo_busca_manual = "Search the manual:";
    t.dica_busca_manual = "Word or phrase (Enter finds the next)";
    t.botao_buscar_manual = "Search";
    t.manual_busca_nao_encontrada = "That phrase was not found in the manual.";
    t.manual_converter_titulo = "1. How to convert, step by step";
    t.manual_converter_texto =
        "1) Choose the NES ROM (.nes) with the Browse button or by dragging the file onto the window, and check where the .gbc ROM will be written (the output is suggested from the input; you can change it).\n"
        "2) Click Analyze ROM (F5) before generating: the report shows mapper, code discovery, coverage in numbers and the risk verdict. Unresolved indirect jumps and low coverage show up there, not afterwards.\n"
        "3) Check the configuration profile and the presentation options (HUD and palette). By default: Automatic profile and presentation as the profile says.\n"
        "4) Click Generate .gbc ROM (Ctrl+Enter). If a file already exists at the output, the GUI asks before overwriting it.\n"
        "5) Read the summary and the report to the end: applied profile with the origin of each decision, declared limits and verdict. Generating the file does not promise a perfect game — an AT RISK verdict is not silent success.\n"
        "6) Test the .gbc in a GBC emulator and, if you can, on real hardware. The output is MBC5, GBC only, with native SM83 code: a port, not an emulator inside the GBC.\n"
        "Extras: the synthetic test ROM button exercises the tool with no game ROM; Save report (Ctrl+S) stores the report as text to attach to a problem report or compare conversions.";
    t.manual_perfis_titulo = "2. Configuration profiles";
    t.manual_perfis_texto =
        "A profile is the set of conversion decisions that vary per ROM (mirroring, screen policy, HUD, palette, sound tick, performance ceilings, neural network), each one a named datum with a declared origin. The profile is resolved on the PC: none of it is interpreted in the generated ROM, so profiles cost no performance on the GBC.\n"
        "Precedence, lowest to highest: generic default → mapper profile → game profile (identified by the PRG+CHR CRC32) → profile chosen in the GUI/CLI → manual adjustments. Each layer only declares what it changes; the rest is inherited.\n"
        "In the selector: Automatic (default) detects from the ROM and forces nothing; Generic skips the mapper and game layers (a what-if-there-were-no-exception test); you can force a mapper or known-game profile, or use your own .perfil file. The built-in game profile today is Antarctic Adventure's, which forces vertical mirroring because the board disagrees with the translation's header — declared data, not a hidden exception.\n"
        "View detected profile shows each decision with the layer it came from. Export profile writes the resolved profile as an editable .perfil (plain text, one decision per line, key = value; a partial file is valid and inherits the rest). Workflow for a new game: view the detected profile → export → edit → convert with the file → the .perfil becomes the reproducible recipe for that conversion.\n"
        "Main keys: espelhamento, tela.politica, apresentacao.hud, apresentacao.paleta, som.tick_desacoplado, desempenho.rede_neural and rede.<front>, descoberta.quadros_trace, limite (free text, repeatable). A profile error is clear and stops the conversion — unknown key, invalid or out-of-range value, with the line number in the file; nothing is silently ignored.";
    t.manual_idiomas_titulo = "3. Languages";
    t.manual_idiomas_texto =
        "Portuguese is the main language and the default; English and Spanish are selectable at the top of the window. Switching is immediate, with no restart, and the preference is remembered between runs. Language names always appear in their own language (Português / English / Español).\n"
        "With English or Spanish, the GUI passes --idioma en/es to the core: help, the perfil command and usage errors answer in that language. The core's conversion report may stay in Portuguese while the CLI does not translate everything — the GUI does not try to translate core output, and numbers, keys and command names are the same in all three languages.\n"
        ".perfil keys and CLI commands always stay in unaccented Portuguese (espelhamento, apresentacao.hud, construir, analisar), whatever the interface language: that is the file and command format, not screen text.";
    t.manual_rede_titulo = "4. Neural network and per-profile training (self-training)";
    t.manual_rede_texto =
        "The neural network is the project's own, runs 100% locally on this PC, and no training data leaves the machine. Hard rule on every front: the network proposes, the deterministic proof decides — no proposal enters the ROM without passing the proof gate, and below the confidence threshold the decision falls back to the deterministic rule.\n"
        "There are 13 switchable fronts in the panel (code vs data, indirect jumps, live flags, hot variables/HRAM, routine roles, camera and HUD, audio driver, illegal opcodes, mapper and IRQ, player camera, audio detail, SRAM and battery, special cases), all off by default in the profile: turning one on is your decision, and a checked front is on for this conversion; unchecked, the profile rules. Classifying is not materializing: some fronts are measured triage while the matching feature (MMC3/IRQ, player camera, DMC) does not exist in the generator yet, and turning a new front on never refuses the conversion.\n"
        "Train for this ROM trains incrementally in the ROM's profile (by CRC): the state lives in the profile's companion file (.perfil.rede, or <rom>.perfil.rede beside the ROM), with trace corpus, counterexamples, weights, precision/rule/confidence per front and the problem reports. View precision per front shows that ROM's numbers; if a front's precision drops below the deterministic rule, it switches off, returns to deterministic, and the window declares it.\n"
        "Train incrementally on every conversion (self-training) runs one training round after generating the .gbc and stores it in the profile; the generated .gbc is not affected if training fails. Export/import trained profile carries configuration plus training state to another PC; importing validates CRC and version and refuses another ROM's state.\n"
        "Honesty: precision measured on a synthetic corpus or on the ROM's own trace does not prove accuracy on an arbitrary commercial ROM — the reference game held out of training is much harder than the synthetics. That is why fronts start off and the deterministic proof stays mandatory.";
    t.manual_relato_titulo = "5. Reporting a problem and reconverting";
    t.manual_relato_texto =
        "Saw something wrong on the GBC or in the emulator? Report a problem in this ROM (Ctrl+R) opens the form: category (color, map, HUD/counter, graphics/holes, sound, slowness, controls, stage progression, froze), moment/scene where it happens, free description and an optional attachment (screenshot, photo or hardware video — video of the real device is the best evidence, because the emulator has hidden defects that hardware showed).\n"
        "The report is stored locally in this ROM's profile (by CRC), exportable with the trained profile, and becomes labeled data: a counterexample and a training and fixing priority for the matching front. View known problems lists what has been reported and each one's state: reported, fixed in the conversion, or awaiting retest.\n"
        "Reconverting: after reporting, training or adjusting the profile, generate the .gbc again and retest the same scene. The next conversion's report lists known problems not yet confirmed. If it is fixed, the state moves to awaiting retest until you confirm on the device; if it persists, report again with the exact moment — a report does not fix anything instantly by itself and promises no fix; it directs where to look.";
    t.manual_tela_titulo = "6. Screen, HUD and color (presentation policies)";
    t.manual_tela_texto =
        "The geometric problem has no lossless solution: the NES draws 256×240 and the GBC shows 160×144. Cropping, compressing a strip and moving the HUD to the Window layer are different policies with declared losses — the report says which one is in use.\n"
        "HUD/score: As the profile says uses the profile's decision. Automatic detects text/counters and reflows without squashing when proven; without proof it falls back to the compressed strip, declaring so in the report. Reflow without squashing (required) refuses the conversion when there is no proof, instead of faking it. The compressed strip takes the top text lines to the Window layer, compressing 28→20 columns by dropping empty columns: readable score and fields, at the declared price of a logo with no space between words and tight REST/SPEED. No HUD turns the strip off.\n"
        "Colors/palette: Vivid on the real LCD (default) pre-compensates the GBC's reflective LCD, so on hardware the color lands close to the NES reference — in an emulator it looks oversaturated, and that is expected. Faithful to the reference is the RGB555 closest to the reference, good for monitors and washed out on the real LCD. Legacy is the old table, from stages up to 12, for comparison only. Color emphasis and grayscale mode from register $2001 are handled generically.\n"
        "Losses that remain policy, not hidden defects: cropped sky and sides in the scene window, NES 64 sprites → GBC 40 (10 per line). The implemented and measured screen policy is the Window strip; direct cropping and a player-following camera exist in the profile format as future policies, and asking for one today is a clear error, never a silent fall to another policy.";
    t.manual_mappers_titulo = "7. Supported mappers and honest limits";
    t.manual_mappers_texto =
        "Generating .gbc through the semantic path today: mapper 0/NROM (PRG 16 or 32 KiB), mapper 2/UxROM (PRG 32–256 KiB, CHR RAM only) and mapper 3/CNROM (PRG 16/32 KiB, CHR ROM 16–64 KiB). UxROM and CNROM were proven with the project's own synthetic ROMs (differential, external emulator, soak) — no commercial game on those mappers has been converted yet, and a real game may exercise paths the synthetic does not.\n"
        "Mapper 1/MMC1 is partial: oracle, discovery and IR proven with a synthetic ROM, but the MMC1 .gbc is not generated yet and the request is refused with a clear error. MMC3 (scanline IRQ) not yet. Any list larger than 0, 2 and 3 generating and 1 in oracle/IR is wrong.\n"
        "Every game comes out with coverage declared in numbers. Code discovery is undecidable in general: any ROM perfect is not a promise of this project, and a jump to code neither discovered nor executed in the oracle's script stops in a visible trap — it never runs garbage silently, but it does not play either.\n"
        "No NES cycle accuracy: timing per frame/effect, sprite 0 approximated. Sound converted channel by channel, with approximated envelope/length, no DMC and no sweep. On the reference game (Antarctic Adventure), gameplay measured 60.43 logic frames/s in the emulator by the reproducible method (stage 15; 600 logic frames in 593 GBC frames); the final proof remains real hardware, and SameBoy/BGB validation is still pending. No version is declared 100% functional.";
    t.manual_cli_titulo = "8. Command-line commands (CLI)";
    t.manual_cli_texto =
        "The GUI calls the Rust core (the nes2gbc executable beside it); in a terminal it is the same core. On Windows, replace nes2gbc with .\\nes2gbc.exe (or .\\target\\release\\nes2gbc.exe in the project folder).\n"
        "nes2gbc versao — core version (the GUI checks it matches its own).\n"
        "nes2gbc ajuda [--idioma en|es] — core help.\n"
        "nes2gbc analisar jogo.nes [--detalhes] — parser, discovery, coverage and risk verdict.\n"
        "nes2gbc construir jogo.nes jogo.gbc --semantica [--perfil name|file.perfil] [--ajuste key=value]... [--sobrescrever] — the current conversion path (what the GUI uses). Without --semantica it runs the old opcode-by-opcode translator, mapper 0 only, kept for comparison.\n"
        "nes2gbc perfil jogo.nes [--perfil ...] [--ajuste key=value]... — detected/resolved profile with the origin of each decision.\n"
        "nes2gbc perfil exportar jogo.nes jogo.perfil — writes the resolved profile as an editable .perfil.\n"
        "nes2gbc explicar jogo.nes $C000 — what an address is (code, data, table) and how it enters the conversion.\n"
        "nes2gbc rede — overall front precision; rede treinar|estado jogo.nes [--perfil file.perfil], rede exportar|importar jogo.nes file.perfil, rede frente jogo.nes <front> sim|nao — per-profile self-training.\n"
        "nes2gbc relato registrar jogo.nes --categoria <key> --descricao <text> [--momento <text>] [--anexo <file>] [--perfil ...]; relato listar jogo.nes; relato estado jogo.nes <id> relatado|corrigido|aguardando_reteste|confirmado|persiste.\n"
        "nes2gbc gerar-rom-teste[-uxrom|-cnrom|-mmc1] teste.nes — the project's own synthetic ROMs, to exercise the tool with no game ROM.";
    t.manual_requisitos_titulo = "9. Requirements";
    t.manual_requisitos_texto =
        "To use it: the GUI and the Rust core of the same version, side by side (dist/ folder), a .nes ROM of yours and a writable output folder. No internet is needed: conversion, network training, reports and this manual are local; only the About links open the browser if you click them. To test the result: a Game Boy Color emulator or a real GBC with a flashcart — the generated .gbc is MBC5 and GBC only; it does not run on a classic Game Boy.\n"
        "To build from source: stable Rust, Qt 6 (Widgets), CMake 3.21 or newer and a C++17 compiler. The Rust core has no external dependencies, so cargo build needs no network. On Windows, close the GUI before rebuilding (a running executable locks the dist/ folder) and run ferramentas/compilar-tudo.ps1, giving the Qt prefix if needed; on Linux, ferramentas/compilar-tudo.sh (on Debian/Ubuntu, also libgl1-mesa-dev and libxkbcommon-dev). The scripts test and build core and GUI, assemble dist/ and stop at once on any failure — they never publish a stale executable thinking it worked.";
    t.manual_problemas_titulo = "10. Troubleshooting common problems";
    t.manual_problemas_texto =
        "• Core not found, or a different version from the GUI: do not mix executables from different builds. Rebuild everything with the ferramentas/ script and use GUI + core together from the same dist/; nes2gbc versao checks the core version.\n"
        "• Mapper refused (including MMC1 with no .gbc): that is the declared limit from section 7, not an error in your ROM. Analyze shows what was detected; forcing another mapper profile does not change the game's board.\n"
        "• AT RISK verdict or low coverage: read the detailed report, consider a larger descoberta.quadros_trace in the profile (more of the game in the oracle's script, at the cost of conversion time) and report the scene where it breaks.\n"
        "• HUD gone, tight score or cropped screen: try HUD Automatic or Reflow; the compressed strip tightens the logo and REST/SPEED by declared policy. A photo or video of real hardware in the report helps more than an emulator screenshot.\n"
        "• Oversaturated colors in the emulator or washed out on the device: the Vivid palette is made for the real LCD and saturates on a monitor; Faithful is for monitors and washes out on the LCD. Compare on the same medium you play on.\n"
        "• Sound with odd tempo or envelope: envelope/length are approximations and there is no DMC/sweep; report it under the sound category with the moment. Slowness or control lag: report with category and scene — turning network fronts on promises no speed; the deterministic proof decides.\n"
        "• Output already exists or cannot be written: confirm overwriting, check the folder is writable and close any emulator/flashcart using the file. On Windows, rebuilding with the GUI open locks dist/: close the GUI first.\n"
        "• Flashcart: generate with a short, simple name (e.g. ANTARCTIC.GBC), copy to the root of a FAT32 microSD and wait for the first flash write (on the GB Pro+ REV.H, ~14–22 s). Do not update that cartridge's firmware: on that model it is factory-frozen and trying to update can kill the cartridge.\n"
        "• Network/report saying the core does not support the command: GUI and core are out of sync — update both together from the same build. In a problem report, your draft stays in the window for resending.";
    t.atalhos = "Shortcuts: Ctrl+O open ROM · F5 analyze · Ctrl+Enter generate .gbc · Ctrl+T train this ROM's network · Ctrl+R report a problem in this ROM · Ctrl+S save report · F1 manual · Shift+F1 about";

    return t;
}

TextosGui textos_espanhol() {
    TextosGui t;
    t.boas_vindas =
        "Bienvenido a nes2gbc. Elige una ROM de NES (.nes), comprueba "
        "dónde saldrá la ROM de Game Boy Color (.gbc) y haz clic en "
        "Analizar ROM o en Generar ROM .gbc.\n"
        "También puedes arrastrar el archivo .nes a esta ventana. "
        "En esta versión (%1): mapper 0 (NROM), 2 (UxROM) y 3 "
        "(CNROM) por la ruta semántica; MMC1 aún sin .gbc. "
        "El perfil de configuración Automático detecta según la ROM; "
        "puedes forzar un perfil, usar un archivo .perfil, ver el "
        "perfil detectado y exportarlo. "
        "El panel Red neuronal de esta ROM entrena la red en el perfil del juego, localmente. Generar no promete un juego perfecto: lee el informe.";
    t.idioma_alterado =
        "Idioma de la interfaz: español. El informe del núcleo sigue "
        "en portugués por ahora (la GUI pasa --idioma es al núcleo).";
    t.rotulo_idioma = "Idioma:";
    t.subtitulo =
        "Recompilador estático de NES a Game Boy Color — "
        "la ROM entra, el .gbc sale.";
    t.etapas =
        "Pasos:  %1 Entrada .nes   %2 Análisis y descubrimiento (M0/M1)   "
        "%3 IR (M2)   %4 Backend SM83 + runtime (M3)   "
        "%5 Vídeo/joypad (M4)   %6 Salida .gbc";
    t.grupo_entrada_saida = "Entrada y salida";
    t.rotulo_entrada = "ROM de NES (entrada):";
    t.dica_entrada = "Ruta del archivo .nes";
    t.rotulo_saida = "ROM .gbc (salida):";
    t.dica_saida = "Dónde se generará la ROM de Game Boy Color";
    t.procurar = "Examinar…";
    t.dialogo_escolher_nes = "Elegir ROM de NES";
    t.filtro_nes = "ROM de NES (*.nes);;Todos los archivos (*)";
    t.dialogo_onde_gerar = "Dónde generar la ROM .gbc";
    t.filtro_gbc = "ROM de Game Boy Color (*.gbc)";
    t.opcao_detalhes = "Informe detallado (funciones, bloques e instrucciones)";
    t.rotulo_perfil = "Perfil de configuración:";
    t.perfil_automatico = "Automático (predeterminado)";
    t.perfil_generico = "Genérico";
    t.perfil_arquivo = "Archivo de perfil…";
    t.dica_combo_perfil =
        "Automático detecta el perfil según la ROM (mapper y juego "
        "conocido), igual que sin perfil. Elige un perfil para forzar "
        "la configuración, o un archivo .perfil exportado antes.";
    t.dica_procurar_perfil = "Elegir otro archivo .perfil";
    t.botao_ver_perfil = "Ver perfil detectado";
    t.dica_ver_perfil =
        "Muestra en el informe el perfil detectado y el origen de "
        "cada decisión, ya con el perfil seleccionado aplicado";
    t.botao_exportar_perfil = "Exportar perfil…";
    t.dica_exportar_perfil =
        "Guarda el perfil detectado de esta ROM en un archivo "
        ".perfil, para editarlo y reutilizarlo después";
    t.botao_analisar = "Analizar ROM";
    t.botao_gerar = "Generar ROM .gbc";
    t.botao_teste = "Generar ROM sintética de prueba…";
    t.botao_salvar = "Guardar informe…";
    t.rotulo_relatorio = "Informe";
    t.arraste_nes = "Arrastra un archivo .nes, por favor.";
    t.rom_entrada = "ROM de entrada: %1";
    t.nucleo_nao_encontrado_aviso =
        "AVISO: núcleo Rust (ejecutable nes2gbc) no encontrado junto a "
        "la GUI ni en el PATH. Compila con el script en ferramentas/ o "
        "apunta la variable NES2GBC_NUCLEO al ejecutable.";
    t.nucleo_nao_encontrado_erro =
        "Núcleo Rust (ejecutable nes2gbc) no encontrado.\n"
        "Compila todo con el script en ferramentas/ o apunta "
        "NES2GBC_NUCLEO al ejecutable.";
    t.nucleo_sem_resposta =
        "AVISO: el núcleo no respondió al comando versao en 3 s; "
        "puede ser antiguo o estar bloqueado: %1";
    t.versao_diferente =
        "AVISO: versión del núcleo distinta de la GUI. Se esperaba "
        "nes2gbc %1, el ejecutable respondió: %2 (%3). Recompila todo "
        "con el script en ferramentas/ para no mezclar versiones.";
    t.versao_nada = "(nada)";
    t.status_nucleo = "Núcleo: %1";
    t.status_nucleo_ausente = "Núcleo no encontrado";
    t.status_concluido = "Completado";
    t.status_terminou_erro = "Terminó con error";
    t.status_nucleo_nao_iniciou = "El núcleo no se inició";
    t.status_relatorio_salvo = "Informe guardado en %1";
    t.status_perfil = "Perfil de configuración: %1";
    t.validar_perfil_sem_arquivo =
        "Elige un archivo de perfil (.perfil) o vuelve el perfil a "
        "Automático.";
    t.perfil_nao_existe = "El archivo de perfil ya no existe:\n%1";
    t.rotulo_arquivo_perfil = "Archivo de perfil: %1";
    t.dialogo_escolher_perfil = "Elegir archivo de perfil";
    t.filtro_perfil =
        "Perfil de configuración (*.perfil);;Todos los archivos (*)";
    t.dialogo_exportar_perfil = "Exportar perfil de configuración";
    t.filtro_perfil_exportar = "Perfil de configuración (*.perfil)";
    t.escolha_rom = "Elige primero la ROM de NES (.nes).";
    t.entrada_nao_existe = "El archivo de entrada no existe:\n%1";
    t.escolha_saida = "Elige dónde se generará la ROM .gbc.";
    t.sobrescrever = "Ya existe un archivo en:\n%1\n\n¿Sobrescribirlo?";
    t.rom_gerado = "ROM generada:\n%1";
    t.perfil_exportado = "Perfil exportado a: %1";
    t.dialogo_rom_teste = "Dónde guardar la ROM sintética de prueba";
    t.filtro_nes_simples = "ROM de NES (*.nes)";
    t.dialogo_salvar_relatorio = "Guardar informe";
    t.filtro_texto = "Texto (*.txt)";
    t.nao_consegui_escrever = "No pude escribir en:\n%1";
    t.operacao_em_andamento =
        "Ya hay una operación en curso; espera a que termine.";
    t.nucleo_timeout =
        "[error] el núcleo superó los 120 s y fue cerrado; "
        "la conversión puede estar bloqueada.";
    t.nucleo_nao_iniciou_erro =
        "[error] no pude iniciar el núcleo (DLL, permiso "
        "o ejecutable no válido).";
    t.erro_codigo = "[error] código %1";
    t.titulo_analisando = "Analizando la ROM";
    t.titulo_gerando = "Generando la ROM .gbc";
    t.titulo_consultando_perfil = "Consultando el perfil detectado";
    t.titulo_exportando_perfil = "Exportando el perfil de configuración";
    t.titulo_gerando_teste = "Generando ROM sintética de prueba";
    t.grupo_opcoes = "Opciones de presentación";
    t.rotulo_hud = "HUD / marcador:";
    t.hud_perfil = "Como manda el perfil";
    t.hud_automatico = "Automático (detectar)";
    t.hud_refluxo = "Reflujo sin aplastar (exigido)";
    t.hud_comprimida = "Franja comprimida (etapa 11)";
    t.hud_desligado = "Sin HUD";
    t.dica_hud = "Automático detecta texto/contadores y refluye sin aplastar cuando está probado; sin prueba cae a la franja comprimida, declarado en el informe.";
    t.rotulo_paleta = "Colores / paleta:";
    t.paleta_perfil = "Como manda el perfil";
    t.paleta_viva = "Viva en el LCD real (predeterminado, etapa 13)";
    t.paleta_fiel = "Fiel a la referencia NES (monitor)";
    t.paleta_legada = "Legada (etapas hasta la 12)";
    t.dica_paleta = "Viva compensa el LCD reflexivo del GBC: en el hardware real el color llega cerca de la referencia NES; en el emulador parece saturado de más. Fiel es el RGB555 más cercano a la referencia, lavado en el LCD real.";
    t.rotulo_resumo = "Resumen de la conversión";
    t.resumo_inicial = "Analice o genere una ROM: aquí aparecen perfil, decisiones de presentación, límites y cuadros/s estimados del informe.";
    t.grupo_rede = "Red neuronal de esta ROM (autoentrenamiento por perfil)";
    t.rede_explicacao =
        "El perfil de esta ROM (por CRC) guarda el corpus de "
        "trazas, los contraejemplos, los pesos y la confianza de "
        "cada frente; el entrenamiento es incremental y se reutiliza "
        "en las próximas conversiones. Entrenamiento 100% local en "
        "este PC: nada se envía fuera. La red solo propone — la "
        "puerta de prueba determinística decide; si la precisión de "
        "un frente cae, vuelve al determinístico y esta ventana lo "
        "declara. Frente marcado: activo en esta conversión; sin "
        "marcar, manda el perfil.";
    t.botao_treinar_rom = "Entrenar para esta ROM";
    t.dica_treinar_rom =
        "Entrena incrementalmente la red neuronal en el perfil de "
        "esta ROM (comando rede treinar del núcleo), reutilizando "
        "el entrenamiento anterior";
    t.botao_precisao_rede = "Ver precisión por frente";
    t.dica_precisao_rede =
        "Consulta el estado de entrenamiento y la precisión de "
        "cada frente para esta ROM (comando rede estado del núcleo)";
    t.botao_exportar_treinado = "Exportar perfil entrenado…";
    t.dica_exportar_treinado =
        "Exporta el perfil entrenado de esta ROM junto al .perfil "
        "(configuración + estado de entrenamiento), para llevarlo "
        "a otro PC";
    t.botao_importar_treinado = "Importar perfil entrenado…";
    t.dica_importar_treinado =
        "Importa un .perfil entrenado para esta ROM y lo selecciona "
        "como perfil activo";
    t.opcao_autotreino = "Entrenar incrementalmente en cada conversión";
    t.dica_autotreino =
        "Tras generar el .gbc, entrena la red para esta ROM y lo "
        "guarda en el perfil; si el núcleo aún no lo soporta, la GUI "
        "lo declara y el .gbc generado no se ve afectado";
    t.dica_frente_rede =
        "Activa el frente rede.%1 en esta conversión. La red solo "
        "propone; la prueba determinística decide qué entra en el "
        ".gbc.";
    t.rede_sem_precisao = "precisión: —";
    t.rede_precisao = "precisión %1% (regla %2%)";
    t.rede_status_inicial =
        "Estado de entrenamiento de esta ROM: aún no consultado en "
        "esta sesión.";
    t.rede_treinado_ok =
        "Entrenamiento de esta ROM actualizado y guardado en el "
        "perfil (local).";
    t.rede_estado_ok = "Precisión por frente de esta ROM actualizada arriba.";
    t.rede_precisao_geral_nota =
        "Mostrando la precisión general del currículo (comando "
        "rede), no la de esta ROM: el núcleo aún no informa por ROM.";
    t.rede_nao_suportado =
        "El núcleo aún no soporta el comando \"%1\" "
        "(autoentrenamiento por perfil, etapa 15). Nada se entrenó "
        "ni se cambió; actualiza el núcleo cuando llegue el frente "
        "del backend. El informe de arriba trae la respuesta del "
        "núcleo.";
    t.rede_autotreino_falhou =
        "El autoentrenamiento tras la conversión no se ejecutó "
        "(núcleo sin soporte aún); el .gbc generado no se vio "
        "afectado.";
    t.rede_exportado_ok = "Perfil entrenado exportado a: %1";
    t.rede_importado_ok = "Perfil entrenado importado y seleccionado: %1";
    t.rede_fallback_declarado =
        "Atención: un frente perdió precisión y volvió al "
        "determinístico (declarado por el núcleo en el informe).";
    t.titulo_treinando_rede = "Entrenando la red para esta ROM";
    t.titulo_precisao_rede = "Consultando la precisión de la red";
    t.titulo_exportando_treinado = "Exportando el perfil entrenado";
    t.titulo_importando_treinado = "Importando el perfil entrenado";
    t.dialogo_exportar_treinado = "Exportar perfil entrenado (.perfil)";
    t.dialogo_importar_treinado = "Importar perfil entrenado (.perfil)";
    t.frente_codigo_dado = "Código × datos";
    t.frente_saltos = "Saltos indirectos";
    t.frente_flags = "Flags vivas";
    t.frente_hram = "Variables calientes (HRAM)";
    t.frente_rotinas = "Papel de las rutinas";
    t.frente_camera_hud = "Cámara y HUD";
    t.frente_audio = "Driver de audio";
    t.frente_ilegais = "Opcodes ilegales";
    t.frente_mapper_irq = "Mapper e IRQ";
    t.frente_camera_jogador = "Cámara del jugador";
    t.frente_audio_detalhe = "Detalle de audio";
    t.frente_sram_bateria = "SRAM y batería";
    t.frente_especiais = "Casos especiales";
    t.grupo_relato = "Problemas de esta ROM (relatar y seguir)";
    t.relato_explicacao = "¿Viste algo mal en esta ROM en el GBC o en el emulador? Relátalo aquí, sin salir de la GUI. El relato se convierte en dato etiquetado en el perfil de esta ROM y entra como prioridad de entrenamiento y de corrección. Todo queda local en este PC, nada se envía fuera, y los relatos salen junto al exportar el perfil (entrenado).";
    t.botao_relatar = "Relatar problema en esta ROM";
    t.dica_relatar = "Abre el formulario de relato: categoría, momento/escena, descripción y foto, captura o vídeo del hardware, si tienes";
    t.botao_problemas_conhecidos = "Ver problemas conocidos";
    t.dica_problemas_conhecidos = "Consulta en el núcleo los problemas ya relatados de esta ROM y el estado de cada uno (comando relato listar)";
    t.rotulo_problemas_conhecidos = "Problemas conocidos de esta ROM:";
    t.relato_lista_vazia = "Ningún problema conocido mostrado aún. Haz clic en Ver problemas conocidos o relata el primero.";
    t.relato_status_inicial = "Relatos de esta ROM: aún no consultados en esta sesión.";
    t.relato_lista_atualizada = "Problemas conocidos de esta ROM actualizados abajo (%1).";
    t.relato_lista_vazia_nucleo = "El núcleo respondió: ningún problema conocido relatado para esta ROM.";
    t.titulo_dialogo_relato = "Relatar problema en esta ROM";
    t.relato_dialogo_explicacao = "Cuenta qué está mal y dónde ocurre. El relato se convierte en dato etiquetado en el perfil de esta ROM, con prioridad de entrenamiento y corrección, todo local y exportable junto al perfil. Una foto o un vídeo del hardware real ayuda mucho a comparar con el emulador.";
    t.relato_rom_atual = "ROM: %1";
    t.rotulo_categoria_relato = "Categoría del problema:";
    t.dica_categoria_relato = "Elige el tipo de problema; la categoría se convierte en la etiqueta del dato en el perfil y orienta entrenamiento y corrección";
    t.categoria_cor = "Color incorrecto";
    t.categoria_mapa = "Mapa / escenario incorrecto";
    t.categoria_hud_contador = "HUD / contador / marcador";
    t.categoria_grafico_buracos = "Gráficos / agujeros / tiles fallando";
    t.categoria_som = "Sonido (fallado, lento o incorrecto)";
    t.categoria_lentidao = "Lentitud / cuadros repetidos";
    t.categoria_controle = "Control (retraso o sin respuesta)";
    t.categoria_progressao = "Progresión de fase (no avanza, vuelve al menú)";
    t.categoria_travou = "Se bloqueó / se congeló";
    t.rotulo_momento_relato = "Momento / escena donde ocurre:";
    t.dica_momento_relato = "Dónde en el juego aparece el problema: pantalla, fase, tramo o situación";
    t.exemplo_momento_relato = "Ej.: título, menú, fase 1, al caer en el agujero, fin de la fase…";
    t.rotulo_descricao_relato = "Descripción del problema:";
    t.dica_descricao_relato = "Describe con tus palabras qué ocurre, qué se esperaba y si ocurre siempre o a veces";
    t.exemplo_descricao_relato = "Ej.: los colores de la pista están cambiados en el GBC real; en el emulador parecen correctos. Ocurre siempre.";
    t.rotulo_anexo_relato = "Adjunto (opcional):";
    t.dica_anexo_relato = "Captura, foto o vídeo del hardware mostrando el problema; el archivo queda referenciado en el relato guardado en el perfil";
    t.exemplo_anexo_relato = "Captura, foto o vídeo del hardware (opcional)";
    t.botao_anexar_relato = "Adjuntar…";
    t.botao_limpar_anexo_relato = "Limpiar";
    t.dialogo_anexar_relato = "Elegir captura, foto o vídeo del problema";
    t.filtro_anexo_relato = "Imagen o vídeo (*.png *.jpg *.jpeg *.gif *.bmp *.webp *.mp4 *.mov *.mkv *.webm);;Todos los archivos (*)";
    t.botao_enviar_relato = "Enviar relato";
    t.botao_cancelar_relato = "Cancelar";
    t.relato_sem_descricao = "Describe el problema antes de enviar: la descripción es el dato que orienta la corrección.";
    t.relato_anexo_nao_existe = "El archivo adjunto ya no existe:\n%1";
    t.relato_enviado_ok = "Problema relatado y guardado en el perfil de esta ROM (local): %1. Entra como prioridad de entrenamiento y corrección; vuelve a probarlo cuando salga una nueva conversión.";
    t.relato_nao_suportado = "El núcleo aún no soporta el comando \"%1\" (relato de problema, etapa 15). El relato NO se guardó. Tu borrador quedó guardado en esta ventana: abre Relatar problema en esta ROM de nuevo para reenviarlo cuando el núcleo se actualice. El informe de arriba trae la respuesta del núcleo.";
    t.relato_listar_nao_suportado = "El núcleo aún no soporta el comando \"%1\" (relato de problema, etapa 15), así que no se pudieron listar los problemas conocidos. Nada se cambió; el informe de arriba trae la respuesta del núcleo.";
    t.titulo_enviando_relato = "Enviando relato del problema";
    t.titulo_listando_problemas = "Consultando problemas conocidos";
    t.estado_relatado = "relatado";
    t.estado_corrigido = "corregido en la conversión";
    t.estado_aguardando_reteste = "esperando nueva prueba";
    t.relato_item = "%1 — %2: %3";
    t.relato_item_sem_detalhe = "%1 — %2";
    t.botao_manual = "Manual";
    t.dica_manual = "Manual integrado de la herramienta, legible sin conexión: convertir, perfiles, idiomas, red neuronal, relato de problema, pantalla/HUD/color, mappers y límites, CLI, requisitos y solución de problemas (F1)";
    t.botao_sobre = "Acerca de";
    t.dica_sobre = "Acerca de nes2gbc: versión, desarrollador, correo, repositorio, licencia GPL v3 y origen del código (Shift+F1)";
    t.titulo_dialogo_sobre = "Acerca de nes2gbc";
    t.sobre_versao = "Versión %1 · etapa %2 de la máquina semántica";
    t.sobre_descricao = "Recompilador estático de NES a Game Boy Color: lee la ROM .nes aportada por el propio usuario y genera una ROM .gbc (MBC5, solo GBC) con código SM83 nativo — un port del juego, no un emulador corriendo dentro del GBC. Las máquinas semánticas de NES y GBC corren en el PC, generan el intermedio y después la ROM nativa.";
    t.sobre_desenvolvedor = "Desarrollador:";
    t.sobre_email = "Correo:";
    t.sobre_repositorio = "Repositorio (código fuente):";
    t.sobre_licenca_titulo = "Licencia";
    t.sobre_licenca_texto = "Software libre bajo la GNU General Public License, versión 3 (GPL-3.0-only): puedes usar, estudiar, modificar y redistribuir nes2gbc; las copias y modificaciones distribuidas siguen bajo la misma licencia, con el código fuente correspondiente, y sin ninguna garantía. Texto completo de la licencia en el repositorio: %1 (archivo LICENSE, también en la carpeta del proyecto).";
    t.sobre_origem_titulo = "Origen del código";
    t.sobre_origem_texto =
        "• Código propio del proyecto: máquinas semánticas de NES y GBC, intermedio (IR), rebajador a SM83, perfiles de configuración y verificación diferencial.\n"
        "• Núcleo en Rust puro, sin dependencias externas: solo los crates del propio workspace, ningún crate de terceros.\n"
        "• Interfaz gráfica en Qt 6 (Widgets), que llama al núcleo Rust junto a ella.\n"
        "• Red neuronal propia, local en el PC (crate rede_neural, también sin dependencias): ella propone, la prueba determinística dispone, y el entrenamiento nunca sale de la máquina.\n"
        "• NESdev Wiki y Pan Docs son referencias de hardware consultadas para entender NES y GBC — referencia, no código copiado.\n"
        "• PyBoy y FCEUX son solo herramientas de prueba y validación fuera del producto: no acompañan a nes2gbc ni entran en la ROM generada.";
    t.sobre_aviso_roms = "Aviso: la licencia GPL v3 cubre el conversor (este programa), no las ROM del usuario. Ninguna ROM de juego se distribuye con nes2gbc, y la licencia no concede ningún derecho sobre los juegos convertidos — usa ROM que tengas derecho a usar.";
    t.botao_fechar = "Cerrar";
    t.titulo_dialogo_manual = "Manual de nes2gbc";
    t.manual_introducao = "Manual integrado de nes2gbc %1 (etapa %2), legible sin conexión, sin internet. Es un resumen sincronizado con la documentación del proyecto (carpeta docs/); el informe de cada conversión sigue siendo la verdad de esa ROM — cobertura, decisiones y límites declarados en números.";
    t.manual_secoes = "Secciones del manual";
    t.rotulo_busca_manual = "Buscar en el manual:";
    t.dica_busca_manual = "Palabra o fragmento (Enter busca el siguiente)";
    t.botao_buscar_manual = "Buscar";
    t.manual_busca_nao_encontrada = "No encontré ese fragmento en el manual.";
    t.manual_converter_titulo = "1. Cómo convertir, paso a paso";
    t.manual_converter_texto =
        "1) Elige la ROM de NES (.nes) con el botón Buscar o arrastrando el archivo a la ventana, y comprueba dónde saldrá la ROM .gbc (la salida se sugiere desde la entrada; se puede cambiar).\n"
        "2) Haz clic en Analizar ROM (F5) antes de generar: el informe muestra mapper, descubrimiento de código, cobertura en números y el veredicto de riesgo. Los saltos indirectos sin resolver y la cobertura baja aparecen ahí, no después.\n"
        "3) Comprueba el perfil de configuración y las opciones de presentación (HUD y paleta). Por defecto: perfil Automático y presentación como manda el perfil.\n"
        "4) Haz clic en Generar ROM .gbc (Ctrl+Enter). Si ya existe un archivo en la salida, la GUI pregunta antes de sobrescribirlo.\n"
        "5) Lee el resumen y el informe hasta el fin: perfil aplicado con el origen de cada decisión, límites declarados y veredicto. Generar el archivo no promete un juego perfecto — un veredicto CON RIESGO no es éxito silencioso.\n"
        "6) Prueba el .gbc en un emulador de GBC y, si puedes, en hardware real. Lo generado es MBC5, solo GBC, con código SM83 nativo: es un port, no un emulador dentro del GBC.\n"
        "Extras: el botón de ROM sintética de prueba ejercita la herramienta sin ROM de juego; Guardar informe (Ctrl+S) guarda el informe en texto para adjuntarlo a un relato o comparar conversiones.";
    t.manual_perfis_titulo = "2. Perfiles de configuración";
    t.manual_perfis_texto =
        "Un perfil es el conjunto de decisiones de conversión que varían por ROM (espejado, política de pantalla, HUD, paleta, tick de sonido, techos de rendimiento, red neuronal), cada una un dato con nombre y origen declarado. El perfil se resuelve en el PC: nada de él se interpreta en la ROM generada, así que el perfil no cuesta rendimiento en el GBC.\n"
        "Precedencia, de menor a mayor: predeterminado genérico → perfil del mapper → perfil del juego (identificado por el CRC32 de PRG+CHR) → perfil elegido en la GUI/CLI → ajustes manuales. Cada capa solo declara lo que cambia; el resto se hereda.\n"
        "En el selector: Automático (predeterminado) detecta desde la ROM y no fuerza nada; Genérico salta las capas de mapper y de juego (prueba de tipo ¿y si no hubiera excepción?); puedes forzar un perfil por mapper o de juego conocido, o usar un archivo .perfil tuyo. Hoy el perfil de juego integrado es el de Antarctic Adventure, que fuerza espejado vertical porque la placa no coincide con la cabecera de la traducción — dato declarado, no excepción escondida.\n"
        "Ver perfil detectado muestra cada decisión con la capa de donde vino. Exportar perfil graba el resuelto como .perfil editable (texto simple, una decisión por línea, clave = valor; un archivo parcial es válido y hereda el resto). Flujo para un juego nuevo: ver el detectado → exportar → editar → convertir con el archivo → el .perfil se convierte en la receta reproducible de esa conversión.\n"
        "Claves principales: espelhamento, tela.politica, apresentacao.hud, apresentacao.paleta, som.tick_desacoplado, desempenho.rede_neural y rede.<frente>, descoberta.quadros_trace, limite (texto libre, repetible). Un error de perfil es claro y detiene la conversión — clave desconocida, valor inválido o fuera de rango, con número de línea en el archivo; nada se ignora en silencio.";
    t.manual_idiomas_titulo = "3. Idiomas";
    t.manual_idiomas_texto =
        "El portugués es el idioma principal y el predeterminado; inglés y español se eligen en el selector de arriba de la ventana. El cambio es inmediato, sin reiniciar, y la preferencia se recuerda entre ejecuciones. Los nombres de los idiomas aparecen siempre en su propia lengua (Português / English / Español).\n"
        "Con inglés o español, la GUI pasa --idioma en/es al núcleo: la ayuda, el comando perfil y los errores de uso responden en ese idioma. El informe de conversión del núcleo puede seguir en portugués mientras la CLI no lo traduzca todo — la GUI no intenta traducir la salida del núcleo, y números, claves y nombres de comando son los mismos en los tres idiomas.\n"
        "Las claves del archivo .perfil y los comandos de la CLI quedan siempre en portugués sin acentos (espelhamento, apresentacao.hud, construir, analisar), sea cual sea el idioma de la interfaz: es el formato del archivo y del comando, no texto de pantalla.";
    t.manual_rede_titulo = "4. Red neuronal y entrenamiento por perfil (autoentrenamiento)";
    t.manual_rede_texto =
        "La red neuronal es propia del proyecto, corre 100% local en este PC y nada del entrenamiento sale de la máquina. Regla dura en todos los frentes: la red propone, la prueba determinística dispone — ninguna propuesta entra en la ROM sin pasar la puerta de prueba, y por debajo del umbral de confianza la decisión cae en la regla determinística.\n"
        "Hay 13 frentes conmutables en el panel (código×dato, saltos indirectos, flags vivas, variables calientes/HRAM, papel de las rutinas, cámara y HUD, driver de audio, opcodes ilegales, mapper e IRQ, cámara del jugador, detalle de audio, SRAM y batería, casos especiales), todos apagados por defecto en el perfil: encender uno es decisión tuya, y un frente marcado se enciende en esta conversión; desmarcado, manda el perfil. Clasificar no es materializar: algunos frentes son triaje medido mientras el recurso correspondiente (MMC3/IRQ, cámara del jugador, DMC) aún no existe en el generador, y encender un frente nuevo nunca rechaza la conversión.\n"
        "Entrenar para esta ROM entrena incrementalmente en el perfil de la ROM (por el CRC): el estado vive en el archivo compañero del perfil (.perfil.rede, o <rom>.perfil.rede junto a la ROM), con corpus de traces, contraejemplos, pesos, precisión/regla/confianza por frente y los relatos de problema. Ver precisión por frente muestra los números de esa ROM; si la precisión de un frente cae por debajo de la regla determinística, se apaga, vuelve al determinístico y la ventana lo declara.\n"
        "Entrenar incrementalmente en cada conversión (autoentrenamiento) corre una ronda de entrenamiento después de generar el .gbc y la guarda en el perfil; el .gbc generado no se ve afectado si el entrenamiento falla. Exportar/importar perfil entrenado lleva configuración + estado de entrenamiento a otro PC; importar valida CRC y versión y rechaza el estado de otra ROM.\n"
        "Honestidad: la precisión medida en corpus sintético o en el trace de la propia ROM no prueba acierto en una ROM comercial arbitraria — el juego de referencia fuera del entrenamiento es mucho más difícil que las sintéticas. Por eso los frentes nacen apagados y la prueba determinística sigue siendo obligatoria.";
    t.manual_relato_titulo = "5. Relatar un problema y reconvertir";
    t.manual_relato_texto =
        "¿Viste algo mal en el GBC o en el emulador? Relatar problema en esta ROM (Ctrl+R) abre el formulario: categoría (color, mapa, HUD/contador, gráfico/agujeros, sonido, lentitud, control, progresión de fase, se bloqueó), momento/escena donde ocurre, descripción libre y adjunto opcional (captura, foto o vídeo del hardware — el vídeo del aparato real es la mejor evidencia, porque el emulador ya escondió un defecto que el hardware mostró).\n"
        "El relato queda guardado localmente en el perfil de esta ROM (por el CRC), exportable junto al perfil entrenado, y entra como dato etiquetado: contraejemplo y prioridad de entrenamiento del frente correspondiente y de corrección. Ver problemas conocidos lista lo ya relatado y el estado de cada uno: relatado, corregido en la conversión o esperando nueva prueba.\n"
        "Reconversión: después de relatar, entrenar o ajustar el perfil, genera el .gbc de nuevo y vuelve a probar la misma escena. El informe de la conversión siguiente lista los problemas conocidos aún no confirmados. Si se corrigió, el estado avanza a esperando nueva prueba hasta que confirmes en el aparato; si persiste, relata de nuevo con el momento exacto — un relato no corrige solo al instante ni promete corrección; orienta dónde mirar.";
    t.manual_tela_titulo = "6. Pantalla, HUD y color (políticas de presentación)";
    t.manual_tela_texto =
        "El problema geométrico no tiene solución sin pérdida: la NES dibuja 256×240 y el GBC muestra 160×144. Cortar, comprimir una franja y mover el HUD a la capa Window son políticas distintas, con pérdidas declaradas — el informe dice cuál está en uso.\n"
        "HUD/marcador: Como manda el perfil usa la decisión del perfil. Automático detecta texto/contador y refluye sin aplastar cuando está probado; sin prueba, cae a la franja comprimida declarándolo en el informe. Reflujo sin aplastar (exigido) rechaza la conversión si no hay prueba, en vez de fingir. La franja comprimida lleva las líneas de texto de arriba a la capa Window comprimiendo 28→20 columnas al descartar columnas vacías: marcador y campos legibles, al precio declarado de un logo sin espacio entre palabras y REST/SPEED apretados. Sin HUD apaga la franja.\n"
        "Colores/paleta: Viva en el LCD real (predeterminado) precompensa el LCD reflexivo del GBC, así que en el hardware el color llega cerca de la referencia de la NES — en el emulador parece demasiado saturada, y eso es lo esperado. Fiel a la referencia es el RGB555 más cercano a la referencia, bueno para monitor y lavado en el LCD real. Legada es la tabla antigua, de las etapas hasta la 12, solo para comparar. El énfasis de color y el modo gris del registro $2001 se tratan de forma genérica.\n"
        "Pérdidas que siguen siendo política, no defecto escondido: cielo y laterales cortados en la ventana de la escena, sprites 64 de la NES → 40 del GBC (10 por línea). La política de pantalla implementada y medida es la franja en la Window; el corte directo y la cámara siguiendo al jugador existen en el formato del perfil como políticas futuras, y pedir una hoy es un error claro, nunca una caída silenciosa a otra.";
    t.manual_mappers_titulo = "7. Mappers soportados y límites honestos";
    t.manual_mappers_texto =
        "Generando .gbc por la ruta semántica hoy: mapper 0/NROM (PRG de 16 o 32 KiB), mapper 2/UxROM (PRG de 32–256 KiB, solo CHR RAM) y mapper 3/CNROM (PRG de 16/32 KiB, CHR ROM de 16–64 KiB). UxROM y CNROM se probaron con ROM sintéticas propias (diferencial, emulador externo, soak) — ningún juego comercial de esos mappers se ha convertido aún, y un juego real puede ejercitar caminos que la sintética no ejercita.\n"
        "El mapper 1/MMC1 está parcial: oráculo, descubrimiento e IR probados con ROM sintética, pero el .gbc del MMC1 aún no se genera y el pedido se rechaza con error claro. MMC3 (IRQ de barrido) aún no. Cualquier lista mayor que 0, 2 y 3 generando y 1 en oráculo/IR está mal.\n"
        "Cada juego sale con cobertura declarada en números. El descubrimiento de código es indecidible en general: cualquier ROM perfecta no es promesa de este proyecto, y un salto a código no descubierto ni ejecutado en el guion del oráculo se detiene en una trampa visible — nunca ejecuta basura en silencio, pero tampoco juega.\n"
        "Sin precisión de ciclos de la NES: temporización por cuadro/efecto, sprite 0 aproximado. Sonido convertido canal a canal, con envelope/length aproximados, sin DMC y sin sweep. En el juego de referencia (Antarctic Adventure), la partida midió 60,43 cuadros de lógica/s en el emulador por el método reproducible (etapa 15; 600 cuadros de lógica en 593 cuadros GBC); la prueba final sigue siendo el hardware real, y la validación en SameBoy/BGB sigue pendiente. Ninguna versión se declara 100% funcional.";
    t.manual_cli_titulo = "8. Comandos de la línea de comandos (CLI)";
    t.manual_cli_texto =
        "La GUI llama al núcleo Rust (ejecutable nes2gbc junto a ella); en la terminal es el mismo núcleo. En Windows, cambia nes2gbc por .\\nes2gbc.exe (o .\\target\\release\\nes2gbc.exe en la carpeta del proyecto).\n"
        "nes2gbc versao — versión del núcleo (la GUI comprueba que sea la misma que la suya).\n"
        "nes2gbc ajuda [--idioma en|es] — ayuda del núcleo.\n"
        "nes2gbc analisar jogo.nes [--detalhes] — parser, descubrimiento, cobertura y veredicto de riesgo.\n"
        "nes2gbc construir jogo.nes jogo.gbc --semantica [--perfil nombre|archivo.perfil] [--ajuste clave=valor]... [--sobrescrever] — la ruta actual de conversión (la que usa la GUI). Sin --semantica corre el traductor antiguo opcode a opcode, solo mapper 0, mantenido para comparar.\n"
        "nes2gbc perfil jogo.nes [--perfil ...] [--ajuste clave=valor]... — perfil detectado/resuelto con el origen de cada decisión.\n"
        "nes2gbc perfil exportar jogo.nes jogo.perfil — graba el perfil resuelto como .perfil editable.\n"
        "nes2gbc explicar jogo.nes $C000 — qué es una dirección (código, dato, tabla) y cómo entra en la conversión.\n"
        "nes2gbc rede — precisión general de los frentes; rede treinar|estado jogo.nes [--perfil archivo.perfil], rede exportar|importar jogo.nes archivo.perfil, rede frente jogo.nes <frente> sim|nao — autoentrenamiento por perfil.\n"
        "nes2gbc relato registrar jogo.nes --categoria <clave> --descricao <texto> [--momento <texto>] [--anexo <archivo>] [--perfil ...]; relato listar jogo.nes; relato estado jogo.nes <id> relatado|corrigido|aguardando_reteste|confirmado|persiste.\n"
        "nes2gbc gerar-rom-teste[-uxrom|-cnrom|-mmc1] teste.nes — ROM sintéticas propias, para ejercitar la herramienta sin ROM de juego.";
    t.manual_requisitos_titulo = "9. Requisitos";
    t.manual_requisitos_texto =
        "Para usarlo: la GUI y el núcleo Rust de la misma versión, lado a lado (carpeta dist/), una ROM .nes tuya y una carpeta de salida escribible. No hace falta internet: conversión, entrenamiento de la red, relatos y este manual son locales; solo los enlaces de Acerca de abren el navegador si haces clic. Para probar el resultado: emulador de Game Boy Color o GBC real con flashcart — el .gbc generado es MBC5 y solo GBC, no corre en Game Boy clásico.\n"
        "Para compilar desde el código fuente: Rust estable, Qt 6 (Widgets), CMake 3.21 o más nuevo y compilador C++17. El núcleo Rust no tiene dependencias externas, así que cargo build no necesita red. En Windows, cierra la GUI antes de recompilar (un ejecutable abierto bloquea la carpeta dist/) y corre el script herramientas/compilar-tudo.ps1, indicando el prefijo de Qt si hace falta; en Linux, herramientas/compilar-tudo.sh (en Debian/Ubuntu, también libgl1-mesa-dev y libxkbcommon-dev). Los scripts prueban y compilan núcleo y GUI, montan dist/ y se detienen al instante ante cualquier fallo — nunca publican un ejecutable viejo creyendo que salió bien.";
    t.manual_problemas_titulo = "10. Solución de problemas comunes";
    t.manual_problemas_texto =
        "• Núcleo no encontrado o versión distinta de la GUI: no mezcles ejecutables de compilaciones diferentes. Recompila todo con el script de herramientas/ y usa GUI + núcleo juntos de la misma dist/; nes2gbc versao comprueba la versión del núcleo.\n"
        "• Mapper rechazado (incluido MMC1 sin .gbc): es el límite declarado de la sección 7, no un error de tu ROM. Analizar muestra lo detectado; forzar otro perfil de mapper no cambia la placa del juego.\n"
        "• Veredicto CON RIESGO o cobertura baja: lee el informe con detalles, considera un descoberta.quadros_trace mayor en el perfil (más del juego en el guion del oráculo, al coste de tiempo de conversión) y relata la escena donde se rompe.\n"
        "• HUD desaparecido, marcador apretado o pantalla cortada: prueba HUD Automático o Reflujo; la franja comprimida aprieta el logo y REST/SPEED por política declarada. Una foto o vídeo del hardware real en el relato ayuda más que una captura de emulador.\n"
        "• Colores saturadas en el emulador o lavadas en el aparato: la paleta Viva está hecha para el LCD real y satura en el monitor; Fiel es para monitor y se lava en el LCD. Compara en el mismo medio en el que juegas.\n"
        "• Sonido con andamento o envelope raro: envelope/length son aproximaciones y no hay DMC/sweep; relata con categoría sonido y el momento. Lentitud o retraso de control: relata con categoría y escena — encender frentes de la red no promete velocidad; quien decide es la prueba determinística.\n"
        "• La salida ya existe o no se graba: confirma la sobrescritura, comprueba que la carpeta sea escribible y cierra el emulador/flashcart que esté usando el archivo. En Windows, recompilar con la GUI abierta bloquea dist/: cierra la GUI antes.\n"
        "• Flashcart: genera con nombre corto y simple (ej.: ANTARCTIC.GBC), copia a la raíz de la microSD en FAT32 y espera la primera grabación en la flash (en el GB Pro+ REV.H, ~14–22 s). No actualices el firmware de ese cartucho: en ese modelo está congelado de fábrica y tratar de actualizarlo puede matar el cartucho.\n"
        "• Red/relato diciendo que el núcleo no soporta el comando: GUI y núcleo están desajustados — actualiza los dos juntos desde la misma compilación. En el relato, tu borrador queda guardado en la ventana para reenviarlo.";
    t.atalhos = "Atajos: Ctrl+O abrir ROM · F5 analizar · Ctrl+Enter generar .gbc · Ctrl+T entrenar la red de esta ROM · Ctrl+R relatar problema en esta ROM · Ctrl+S guardar informe · F1 manual · Shift+F1 acerca de";

    return t;
}

const TextosGui &textos_do_idioma(Idioma idioma) {
    static const TextosGui portugues = textos_portugues();
    static const TextosGui ingles = textos_ingles();
    static const TextosGui espanhol = textos_espanhol();
    switch (idioma) {
    case Idioma::Ingles:
        return ingles;
    case Idioma::Espanhol:
        return espanhol;
    case Idioma::Portugues:
        return portugues;
    }
    return portugues;
}

// Os textos da tabela são UTF-8 no código-fonte.
QString texto(const char *bruto) { return QString::fromUtf8(bruto); }

QString codigo_do_idioma(Idioma idioma) {
    switch (idioma) {
    case Idioma::Ingles:
        return QStringLiteral("en");
    case Idioma::Espanhol:
        return QStringLiteral("es");
    case Idioma::Portugues:
        return QStringLiteral("pt");
    }
    return QStringLiteral("pt");
}

Idioma idioma_do_codigo(const QString &codigo) {
    if (codigo == QStringLiteral("en")) {
        return Idioma::Ingles;
    }
    if (codigo == QStringLiteral("es")) {
        return Idioma::Espanhol;
    }
    return Idioma::Portugues; // padrão/principal, inclusive código inválido
}

// Preferência lembrada entre execuções (registro no Windows, arquivo de
// configuração no Linux/macOS). Sem preferência salva: português.
Idioma ler_idioma_salvo() {
    const QSettings configuracoes;
    return idioma_do_codigo(
        configuracoes.value(QStringLiteral("idioma"), QStringLiteral("pt"))
            .toString());
}

void salvar_idioma(Idioma idioma) {
    QSettings configuracoes;
    configuracoes.setValue(QStringLiteral("idioma"),
                           codigo_do_idioma(idioma));
}

QString localizar_nucleo() {
    const QString do_ambiente = qEnvironmentVariable("NES2GBC_NUCLEO");
    if (!do_ambiente.isEmpty() && QFileInfo::exists(do_ambiente)) {
        return do_ambiente;
    }
    const QString nome =
#ifdef Q_OS_WIN
        QStringLiteral("nes2gbc.exe");
#else
        QStringLiteral("nes2gbc");
#endif
    const QString pasta_app = QCoreApplication::applicationDirPath();
    const QStringList candidatos = {
        pasta_app + "/" + nome,
        pasta_app + "/../target/release/" + nome,
        pasta_app + "/../../target/release/" + nome,
        QDir::currentPath() + "/target/release/" + nome,
    };
    for (const QString &candidato : candidatos) {
        const QString limpo = QDir::cleanPath(candidato);
        if (QFileInfo::exists(limpo)) {
            return limpo;
        }
    }
    return QStandardPaths::findExecutable(QStringLiteral("nes2gbc"));
}

class JanelaPrincipal : public QMainWindow {
public:
    JanelaPrincipal() {
        idioma_ = ler_idioma_salvo();
        setWindowTitle(QStringLiteral("nes2gbc %1 — NES → Game Boy Color")
                           .arg(VERSAO_NES2GBC));
        {
            QPixmap icone(64, 64);
            icone.fill(Qt::transparent);
            QPainter pintor(&icone);
            pintor.setRenderHint(QPainter::Antialiasing);
            pintor.setBrush(QColor(0x2b, 0x6c, 0xb0));
            pintor.setPen(Qt::NoPen);
            pintor.drawRoundedRect(2, 14, 26, 36, 4, 4);
            pintor.setBrush(QColor(0x38, 0xa1, 0x69));
            pintor.drawRoundedRect(36, 8, 26, 48, 5, 5);
            pintor.setBrush(Qt::white);
            pintor.drawRect(8, 22, 14, 10);
            pintor.drawRect(42, 16, 14, 14);
            setWindowIcon(QIcon(icone));
        }
        resize(960, 800);
        setAcceptDrops(true);
        montar_interface();
        registrar(texto(textos().boas_vindas).arg(VERSAO_NES2GBC));
        const QString nucleo = localizar_nucleo();
        if (!nucleo.isEmpty()) {
            verificar_versao_nucleo(nucleo);
        }
        if (nucleo.isEmpty()) {
            registrar(texto(textos().nucleo_nao_encontrado_aviso));
            definir_status(EstadoStatus::NucleoAusente);
        } else {
            definir_status(EstadoStatus::Nucleo, nucleo);
        }
    }

    void definir_entrada(const QString &caminho) {
        campo_entrada_->setText(caminho);
        // Trocar a entrada invalida a saída manual anterior: o segundo
        // jogo não pode mirar o .gbc do primeiro.
        saida_manual_ = false;
        sugerir_saida();
        atualizar_etapas(false, false);
    }

    void definir_saida(const QString &caminho) {
        saida_manual_ = true;
        campo_saida_->setText(caminho);
    }

    // Modo de teste (--captura-relato): mostra o diálogo de relato
    // sem validar a entrada, para a captura conferir o formulário.
    void mostrar_dialogo_relato_para_captura() {
        QDialog *dialogo = construir_dialogo_relato();
        dialogo->setAttribute(Qt::WA_DeleteOnClose);
        dialogo->show();
    }

    // Modos de teste (--captura-sobre / --captura-manual): mostram o
    // diálogo sem exec, para a captura conferir o conteúdo.
    void mostrar_dialogo_sobre_para_captura() {
        QDialog *dialogo = construir_dialogo_sobre();
        dialogo->setAttribute(Qt::WA_DeleteOnClose);
        dialogo->show();
    }

    void mostrar_dialogo_manual_para_captura() {
        QDialog *dialogo = construir_dialogo_manual();
        dialogo->setAttribute(Qt::WA_DeleteOnClose);
        dialogo->show();
    }

protected:
    void dragEnterEvent(QDragEnterEvent *evento) override {
        if (evento->mimeData()->hasUrls()) {
            evento->acceptProposedAction();
        }
    }

    void dropEvent(QDropEvent *evento) override {
        for (const QUrl &url : evento->mimeData()->urls()) {
            const QString caminho = url.toLocalFile();
            if (caminho.endsWith(QStringLiteral(".nes"), Qt::CaseInsensitive)) {
                definir_entrada(caminho);
                registrar(texto(textos().rom_entrada).arg(caminho));
                evento->acceptProposedAction();
                return;
            }
        }
        registrar(texto(textos().arraste_nes));
    }

private:
    // Estado da barra de status guardado como chave + detalhe (caminho),
    // para re-traduzir na troca de idioma sem perder a informação.
    enum class EstadoStatus {
        Nenhum,
        Nucleo,
        NucleoAusente,
        Executando,
        Concluido,
        Erro,
        NucleoNaoIniciou,
        RelatorioSalvo,
        PerfilArquivo
    };

    Idioma idioma_ = Idioma::Portugues;
    QLabel *rotulo_idioma_ = nullptr;
    QComboBox *combo_idioma_ = nullptr;
    QPushButton *botao_manual_ = nullptr;
    QPushButton *botao_sobre_ = nullptr;
    QLabel *subtitulo_ = nullptr;
    QGroupBox *grupo_ = nullptr;
    QLabel *rotulo_entrada_ = nullptr;
    QPushButton *botao_procurar_entrada_ = nullptr;
    QLabel *rotulo_saida_ = nullptr;
    QPushButton *botao_procurar_saida_ = nullptr;
    QLineEdit *campo_entrada_ = nullptr;
    QLineEdit *campo_saida_ = nullptr;
    QCheckBox *opcao_detalhes_ = nullptr;
    QLabel *rotulo_perfil_ = nullptr;
    QComboBox *combo_perfil_ = nullptr;
    QPushButton *botao_procurar_perfil_ = nullptr;
    QPushButton *botao_ver_perfil_ = nullptr;
    QPushButton *botao_exportar_perfil_ = nullptr;
    QLabel *rotulo_arquivo_perfil_ = nullptr;
    QGroupBox *grupo_opcoes_ = nullptr;
    QLabel *rotulo_hud_ = nullptr;
    QComboBox *combo_hud_ = nullptr;
    QLabel *rotulo_paleta_ = nullptr;
    QComboBox *combo_paleta_ = nullptr;
    QLabel *rotulo_resumo_ = nullptr;
    QLabel *resumo_ = nullptr;
    QLabel *atalhos_ = nullptr;
    QGroupBox *grupo_rede_ = nullptr;
    QLabel *rede_explicacao_ = nullptr;
    QPushButton *botao_treinar_rom_ = nullptr;
    QPushButton *botao_precisao_rede_ = nullptr;
    QPushButton *botao_exportar_treinado_ = nullptr;
    QPushButton *botao_importar_treinado_ = nullptr;
    QCheckBox *opcao_autotreino_ = nullptr;
    QLabel *rede_status_ = nullptr;
    // Uma frente da rede: chave do perfil (rede.<chave>), caixa
    // liga/desliga, rótulo de precisão e última precisão reportada
    // pelo núcleo (vazia = ainda não reportada nesta sessão).
    struct FrenteRedeGui {
        const char *chave = nullptr;
        const char *TextosGui::*nome = nullptr;
        QCheckBox *caixa = nullptr;
        QLabel *rotulo_precisao = nullptr;
        QString precisao = QString();
        QString precisao_regra = QString();
    };
    std::array<FrenteRedeGui, 13> frentes_rede_ = {{
        {"codigo_dado", &TextosGui::frente_codigo_dado},
        {"saltos", &TextosGui::frente_saltos},
        {"flags", &TextosGui::frente_flags},
        {"hram", &TextosGui::frente_hram},
        {"rotinas", &TextosGui::frente_rotinas},
        {"camera_hud", &TextosGui::frente_camera_hud},
        {"audio", &TextosGui::frente_audio},
        {"ilegais", &TextosGui::frente_ilegais},
        {"mapper_irq", &TextosGui::frente_mapper_irq},
        {"camera_jogador", &TextosGui::frente_camera_jogador},
        {"audio_detalhe", &TextosGui::frente_audio_detalhe},
        {"sram_bateria", &TextosGui::frente_sram_bateria},
        {"especiais", &TextosGui::frente_especiais},
    }};
    // Chave da tabela com o estado do treino, p/ re-traduzir; detalhe
    // guarda caminho quando o texto tem %1.
    const char *TextosGui::*chave_status_rede_ =
        &TextosGui::rede_status_inicial;
    QString detalhe_status_rede_;
    QGroupBox *grupo_relato_ = nullptr;
    QLabel *relato_explicacao_ = nullptr;
    QPushButton *botao_relatar_ = nullptr;
    QPushButton *botao_problemas_conhecidos_ = nullptr;
    QLabel *rotulo_problemas_conhecidos_ = nullptr;
    QListWidget *lista_problemas_ = nullptr;
    QLabel *relato_status_ = nullptr;
    // Categoria do relato: chave que vai para a CLI (--categoria) e
    // campo da tabela com o nome visível nos três idiomas.
    struct CategoriaRelatoGui {
        const char *chave = nullptr;
        const char *TextosGui::*nome = nullptr;
    };
    std::array<CategoriaRelatoGui, 9> categorias_relato_ = {{
        {"cor", &TextosGui::categoria_cor},
        {"mapa", &TextosGui::categoria_mapa},
        {"hud_contador", &TextosGui::categoria_hud_contador},
        {"grafico_buracos", &TextosGui::categoria_grafico_buracos},
        {"som", &TextosGui::categoria_som},
        {"lentidao", &TextosGui::categoria_lentidao},
        {"controle", &TextosGui::categoria_controle},
        {"progressao", &TextosGui::categoria_progressao},
        {"travou", &TextosGui::categoria_travou},
    }};
    // Seções do Manual embutido, na ordem do índice: título e corpo
    // são campos da tabela de textos (pt/en/es conferidos).
    struct SecaoManualGui {
        const char *TextosGui::*titulo = nullptr;
        const char *TextosGui::*corpo = nullptr;
    };
    const std::array<SecaoManualGui, 10> secoes_manual_ = {{
        {&TextosGui::manual_converter_titulo,
         &TextosGui::manual_converter_texto},
        {&TextosGui::manual_perfis_titulo, &TextosGui::manual_perfis_texto},
        {&TextosGui::manual_idiomas_titulo,
         &TextosGui::manual_idiomas_texto},
        {&TextosGui::manual_rede_titulo, &TextosGui::manual_rede_texto},
        {&TextosGui::manual_relato_titulo, &TextosGui::manual_relato_texto},
        {&TextosGui::manual_tela_titulo, &TextosGui::manual_tela_texto},
        {&TextosGui::manual_mappers_titulo,
         &TextosGui::manual_mappers_texto},
        {&TextosGui::manual_cli_titulo, &TextosGui::manual_cli_texto},
        {&TextosGui::manual_requisitos_titulo,
         &TextosGui::manual_requisitos_texto},
        {&TextosGui::manual_problemas_titulo,
         &TextosGui::manual_problemas_texto},
    }};
    // Problema conhecido reportado pelo núcleo (ou recém-relatado com
    // sucesso): chave de categoria, chave de estado
    // (relatado|corrigido|aguardando_reteste) e detalhe como veio.
    struct ProblemaConhecidoGui {
        QString categoria;
        QString estado;
        QString detalhe;
    };
    std::vector<ProblemaConhecidoGui> problemas_conhecidos_;
    // Rascunho do relato: sobrevive a núcleo sem suporte, para o
    // usuário reenviar sem redigitar. Limpa só com envio confirmado.
    struct RascunhoRelatoGui {
        QString categoria;
        QString momento;
        QString descricao;
        QString anexo;
    };
    RascunhoRelatoGui rascunho_relato_;
    bool tem_rascunho_relato_ = false;
    // Verdadeiro entre "Ver problemas conhecidos" e a resposta: a
    // lista do núcleo é a verdade e substitui a mostrada.
    bool aguardando_lista_problemas_ = false;
    int problemas_na_ultima_saida_ = 0;
    const char *TextosGui::*chave_status_relato_ =
        &TextosGui::relato_status_inicial;
    QString detalhe_status_relato_;
    QProgressBar *progresso_ = nullptr;
    QString saida_nucleo_;
    // Caminho do .perfil escolhido (só vale com "Arquivo de perfil…"
    // selecionado) e último perfil válido, para voltar a ele se o
    // diálogo de arquivo for cancelado.
    QString caminho_arquivo_perfil_;
    int indice_perfil_anterior_ = 0;
    QPushButton *botao_analisar_ = nullptr;
    QPushButton *botao_gerar_ = nullptr;
    QPushButton *botao_teste_ = nullptr;
    QPushButton *botao_salvar_ = nullptr;
    QLabel *rotulo_relatorio_ = nullptr;
    QPlainTextEdit *relatorio_ = nullptr;
    QLabel *etapas_ = nullptr;
    bool etapas_analisado_ = false;
    bool etapas_gerado_ = false;
    EstadoStatus estado_status_ = EstadoStatus::Nenhum;
    QString detalhe_status_;
    const char *TextosGui::*titulo_status_ = nullptr;
    QProcess *processo_ = nullptr;
    QTimer *temporizador_ = nullptr;
    bool saida_manual_ = false;
    bool processo_encerrado_ = false;

    const TextosGui &textos() const { return textos_do_idioma(idioma_); }

    void definir_status(EstadoStatus estado,
                        const QString &detalhe = QString(),
                        const char *TextosGui::*titulo = nullptr) {
        estado_status_ = estado;
        detalhe_status_ = detalhe;
        titulo_status_ = titulo;
        aplicar_status();
    }

    void aplicar_status() {
        switch (estado_status_) {
        case EstadoStatus::Nenhum:
            return;
        case EstadoStatus::Nucleo:
            statusBar()->showMessage(
                texto(textos().status_nucleo).arg(detalhe_status_));
            return;
        case EstadoStatus::NucleoAusente:
            statusBar()->showMessage(texto(textos().status_nucleo_ausente));
            return;
        case EstadoStatus::Executando:
            if (titulo_status_ != nullptr) {
                statusBar()->showMessage(texto(textos().*titulo_status_) +
                                         QStringLiteral("…"));
            }
            return;
        case EstadoStatus::Concluido:
            statusBar()->showMessage(texto(textos().status_concluido));
            return;
        case EstadoStatus::Erro:
            statusBar()->showMessage(texto(textos().status_terminou_erro));
            return;
        case EstadoStatus::NucleoNaoIniciou:
            statusBar()->showMessage(
                texto(textos().status_nucleo_nao_iniciou));
            return;
        case EstadoStatus::RelatorioSalvo:
            statusBar()->showMessage(
                texto(textos().status_relatorio_salvo).arg(detalhe_status_));
            return;
        case EstadoStatus::PerfilArquivo:
            statusBar()->showMessage(
                texto(textos().status_perfil).arg(detalhe_status_));
            return;
        }
    }

    void verificar_versao_nucleo(const QString &nucleo) {
        QProcess processo;
        processo.start(nucleo, {QStringLiteral("versao")});
        if (!processo.waitForFinished(3000)) {
            processo.kill();
            registrar(texto(textos().nucleo_sem_resposta).arg(nucleo));
            return;
        }
        const QString saida =
            QString::fromUtf8(processo.readAllStandardOutput()).trimmed();
        if (saida != QStringLiteral("nes2gbc ") + VERSAO_NES2GBC) {
            registrar(texto(textos().versao_diferente)
                          .arg(VERSAO_NES2GBC,
                               saida.isEmpty() ? texto(textos().versao_nada)
                                               : saida,
                               nucleo));
        }
    }

    void montar_interface() {
        auto *central = new QWidget(this);
        auto *raiz = new QVBoxLayout(central);
        raiz->setContentsMargins(18, 16, 18, 14);
        raiz->setSpacing(12);

        // Título à esquerda, seletor de idioma à direita. Os nomes dos
        // idiomas ficam sempre na própria língua (Português / English /
        // Español), como é o costume; só o rótulo se traduz.
        auto *linha_titulo = new QHBoxLayout();
        auto *titulo = new QLabel(QStringLiteral("nes2gbc"), central);
        QFont fonte_titulo = titulo->font();
        fonte_titulo.setPointSize(22);
        fonte_titulo.setBold(true);
        titulo->setFont(fonte_titulo);
        rotulo_idioma_ = new QLabel(central);
        combo_idioma_ = new QComboBox(central);
        combo_idioma_->addItem(QStringLiteral("Português"),
                               QStringLiteral("pt"));
        combo_idioma_->addItem(QStringLiteral("English"),
                               QStringLiteral("en"));
        combo_idioma_->addItem(QStringLiteral("Español"),
                               QStringLiteral("es"));
        combo_idioma_->setCurrentIndex(
            combo_idioma_->findData(codigo_do_idioma(idioma_)));
        connect(combo_idioma_, qOverload<int>(&QComboBox::currentIndexChanged),
                this, [this](int indice) { ao_mudar_idioma(indice); });
        // Manual e Sobre sempre visíveis na linha do título (F1 e
        // Shift+F1 também abrem): origem, licença e manual não podem
        // ficar escondidos atrás de menu.
        botao_manual_ = new QPushButton(central);
        botao_sobre_ = new QPushButton(central);
        connect(botao_manual_, &QPushButton::clicked, this,
                [this] { abrir_manual(); });
        connect(botao_sobre_, &QPushButton::clicked, this,
                [this] { abrir_sobre(); });
        linha_titulo->addWidget(titulo);
        linha_titulo->addStretch(1);
        linha_titulo->addWidget(botao_manual_);
        linha_titulo->addWidget(botao_sobre_);
        linha_titulo->addWidget(rotulo_idioma_);
        linha_titulo->addWidget(combo_idioma_);
        raiz->addLayout(linha_titulo);

        subtitulo_ = new QLabel(central);
        subtitulo_->setWordWrap(true);
        raiz->addWidget(subtitulo_);

        etapas_ = new QLabel(central);
        etapas_->setWordWrap(true);
        raiz->addWidget(etapas_);

        grupo_ = new QGroupBox(central);
        auto *grade = new QVBoxLayout(grupo_);

        auto linha_campo = [&](QLabel *&rotulo, QLineEdit *&campo,
                               QPushButton *&botao, auto ao_clicar) {
            auto *linha = new QHBoxLayout();
            rotulo = new QLabel(grupo_);
            rotulo->setMinimumWidth(150);
            campo = new QLineEdit(grupo_);
            botao = new QPushButton(grupo_);
            connect(botao, &QPushButton::clicked, this, ao_clicar);
            linha->addWidget(rotulo);
            linha->addWidget(campo, 1);
            linha->addWidget(botao);
            grade->addLayout(linha);
        };

        linha_campo(rotulo_entrada_, campo_entrada_, botao_procurar_entrada_,
                    [this] {
                        const QString caminho = QFileDialog::getOpenFileName(
                            this, texto(textos().dialogo_escolher_nes),
                            QString(), texto(textos().filtro_nes));
                        if (!caminho.isEmpty()) {
                            definir_entrada(caminho);
                        }
                    });
        linha_campo(rotulo_saida_, campo_saida_, botao_procurar_saida_,
                    [this] {
                        const QString caminho = QFileDialog::getSaveFileName(
                            this, texto(textos().dialogo_onde_gerar),
                            campo_saida_->text(), texto(textos().filtro_gbc));
                        if (!caminho.isEmpty()) {
                            definir_saida(com_extensao_gbc(caminho));
                        }
                    });
        connect(campo_saida_, &QLineEdit::textEdited, this,
                [this](const QString &) { saida_manual_ = true; });

        opcao_detalhes_ = new QCheckBox(grupo_);
        opcao_detalhes_->setChecked(false);
        grade->addWidget(opcao_detalhes_);

        // Perfil de configuração: o valor guardado em cada item é o que
        // vai para a CLI em --perfil (nome embutido); "arquivo" é o
        // caso especial em que o valor é o caminho do .perfil escolhido.
        // Os itens de mapper/jogo são nomes próprios, iguais nos três
        // idiomas; automático/genérico/arquivo se traduzem em
        // aplicar_idioma(), achados pelo valor guardado.
        auto *linha_perfil = new QHBoxLayout();
        rotulo_perfil_ = new QLabel(grupo_);
        rotulo_perfil_->setMinimumWidth(150);
        combo_perfil_ = new QComboBox(grupo_);
        combo_perfil_->addItem(QString(), QStringLiteral("automatico"));
        combo_perfil_->addItem(QString(), QStringLiteral("generico"));
        combo_perfil_->addItem(QStringLiteral("Mapper 0/NROM"),
                               QStringLiteral("mapper-0"));
        combo_perfil_->addItem(QStringLiteral("Mapper 2/UxROM"),
                               QStringLiteral("mapper-2"));
        combo_perfil_->addItem(QStringLiteral("Mapper 3/CNROM"),
                               QStringLiteral("mapper-3"));
        combo_perfil_->addItem(QStringLiteral("Mapper 1/MMC1"),
                               QStringLiteral("mapper-1"));
        combo_perfil_->addItem(QStringLiteral("Antarctic Adventure"),
                               QStringLiteral("antarctic-adventure"));
        combo_perfil_->addItem(QString(), QStringLiteral("arquivo"));
        combo_perfil_->setCurrentIndex(0);
        botao_procurar_perfil_ = new QPushButton(grupo_);
        botao_procurar_perfil_->setEnabled(false);
        botao_ver_perfil_ = new QPushButton(grupo_);
        botao_exportar_perfil_ = new QPushButton(grupo_);
        connect(combo_perfil_, qOverload<int>(&QComboBox::currentIndexChanged),
                this, [this](int indice) { ao_mudar_perfil(indice); });
        connect(botao_procurar_perfil_, &QPushButton::clicked, this, [this] {
            escolher_arquivo_perfil();
            atualizar_rotulo_arquivo_perfil();
        });
        connect(botao_ver_perfil_, &QPushButton::clicked, this,
                [this] { ver_perfil(); });
        connect(botao_exportar_perfil_, &QPushButton::clicked, this,
                [this] { exportar_perfil(); });
        linha_perfil->addWidget(rotulo_perfil_);
        linha_perfil->addWidget(combo_perfil_, 1);
        linha_perfil->addWidget(botao_procurar_perfil_);
        linha_perfil->addWidget(botao_ver_perfil_);
        linha_perfil->addWidget(botao_exportar_perfil_);
        grade->addLayout(linha_perfil);

        rotulo_arquivo_perfil_ = new QLabel(grupo_);
        rotulo_arquivo_perfil_->setWordWrap(true);
        rotulo_arquivo_perfil_->setContentsMargins(162, 0, 0, 0);
        rotulo_arquivo_perfil_->hide();
        grade->addWidget(rotulo_arquivo_perfil_);
        raiz->addWidget(grupo_);

        grupo_opcoes_ = new QGroupBox(central);
        auto *coluna_opcoes = new QVBoxLayout(grupo_opcoes_);
        auto *linha_hud = new QHBoxLayout();
        rotulo_hud_ = new QLabel(grupo_opcoes_);
        rotulo_hud_->setMinimumWidth(150);
        combo_hud_ = new QComboBox(grupo_opcoes_);
        combo_hud_->addItem(QString(), QStringLiteral("perfil"));
        combo_hud_->addItem(QString(), QStringLiteral("automatico"));
        combo_hud_->addItem(QString(), QStringLiteral("refluxo"));
        combo_hud_->addItem(QString(), QStringLiteral("faixa-comprimida"));
        combo_hud_->addItem(QString(), QStringLiteral("desligado"));
        combo_hud_->setCurrentIndex(0);
        linha_hud->addWidget(rotulo_hud_);
        linha_hud->addWidget(combo_hud_, 1);
        coluna_opcoes->addLayout(linha_hud);
        auto *linha_paleta = new QHBoxLayout();
        rotulo_paleta_ = new QLabel(grupo_opcoes_);
        rotulo_paleta_->setMinimumWidth(150);
        combo_paleta_ = new QComboBox(grupo_opcoes_);
        combo_paleta_->addItem(QString(), QStringLiteral("perfil"));
        combo_paleta_->addItem(QString(), QStringLiteral("viva-lcd"));
        combo_paleta_->addItem(QString(), QStringLiteral("fiel"));
        combo_paleta_->addItem(QString(), QStringLiteral("legada"));
        combo_paleta_->setCurrentIndex(0);
        linha_paleta->addWidget(rotulo_paleta_);
        linha_paleta->addWidget(combo_paleta_, 1);
        coluna_opcoes->addLayout(linha_paleta);
        raiz->addWidget(grupo_opcoes_);

        // Rede neural desta ROM (etapa 15): treino por perfil, precisão
        // por frente, liga/desliga e exportar/importar o treinado.
        grupo_rede_ = new QGroupBox(central);
        auto *coluna_rede = new QVBoxLayout(grupo_rede_);
        rede_explicacao_ = new QLabel(grupo_rede_);
        rede_explicacao_->setWordWrap(true);
        coluna_rede->addWidget(rede_explicacao_);
        auto *grade_frentes = new QGridLayout();
        grade_frentes->setHorizontalSpacing(18);
        grade_frentes->setVerticalSpacing(2);
        for (std::size_t i = 0; i < frentes_rede_.size(); ++i) {
            FrenteRedeGui &frente = frentes_rede_[i];
            frente.caixa = new QCheckBox(grupo_rede_);
            frente.caixa->setChecked(false);
            frente.rotulo_precisao = new QLabel(grupo_rede_);
            auto *celula = new QHBoxLayout();
            celula->addWidget(frente.caixa);
            celula->addWidget(frente.rotulo_precisao);
            celula->addStretch(1);
            grade_frentes->addLayout(celula, static_cast<int>(i / 2),
                                     static_cast<int>(i % 2));
        }
        coluna_rede->addLayout(grade_frentes);
        auto *linha_botoes_rede = new QHBoxLayout();
        botao_treinar_rom_ = new QPushButton(grupo_rede_);
        botao_treinar_rom_->setStyleSheet(QStringLiteral(
            "QPushButton { font-weight: bold; padding: 6px 14px; }"));
        botao_precisao_rede_ = new QPushButton(grupo_rede_);
        botao_exportar_treinado_ = new QPushButton(grupo_rede_);
        botao_importar_treinado_ = new QPushButton(grupo_rede_);
        connect(botao_treinar_rom_, &QPushButton::clicked, this,
                [this] { treinar_rede_rom(false); });
        connect(botao_precisao_rede_, &QPushButton::clicked, this,
                [this] { ver_precisao_rede(); });
        connect(botao_exportar_treinado_, &QPushButton::clicked, this,
                [this] { exportar_treinado(); });
        connect(botao_importar_treinado_, &QPushButton::clicked, this,
                [this] { importar_treinado(); });
        linha_botoes_rede->addWidget(botao_treinar_rom_);
        linha_botoes_rede->addWidget(botao_precisao_rede_);
        linha_botoes_rede->addWidget(botao_exportar_treinado_);
        linha_botoes_rede->addWidget(botao_importar_treinado_);
        linha_botoes_rede->addStretch(1);
        coluna_rede->addLayout(linha_botoes_rede);
        opcao_autotreino_ = new QCheckBox(grupo_rede_);
        opcao_autotreino_->setChecked(true);
        coluna_rede->addWidget(opcao_autotreino_);
        rede_status_ = new QLabel(grupo_rede_);
        rede_status_->setWordWrap(true);
        rede_status_->setFrameShape(QFrame::StyledPanel);
        coluna_rede->addWidget(rede_status_);
        raiz->addWidget(grupo_rede_);

        // Problemas desta ROM (etapa 15): canal de retorno. Botão de
        // relato bem visível + lista de problemas conhecidos com o
        // estado de cada um, quando o núcleo reportar.
        grupo_relato_ = new QGroupBox(central);
        auto *coluna_relato = new QVBoxLayout(grupo_relato_);
        relato_explicacao_ = new QLabel(grupo_relato_);
        relato_explicacao_->setWordWrap(true);
        coluna_relato->addWidget(relato_explicacao_);
        auto *linha_botoes_relato = new QHBoxLayout();
        botao_relatar_ = new QPushButton(grupo_relato_);
        botao_relatar_->setStyleSheet(QStringLiteral(
            "QPushButton { font-weight: bold; padding: 6px 14px; }"));
        botao_problemas_conhecidos_ = new QPushButton(grupo_relato_);
        connect(botao_relatar_, &QPushButton::clicked, this,
                [this] { abrir_dialogo_relato(); });
        connect(botao_problemas_conhecidos_, &QPushButton::clicked, this,
                [this] { listar_problemas(); });
        linha_botoes_relato->addWidget(botao_relatar_);
        linha_botoes_relato->addWidget(botao_problemas_conhecidos_);
        linha_botoes_relato->addStretch(1);
        coluna_relato->addLayout(linha_botoes_relato);
        rotulo_problemas_conhecidos_ = new QLabel(grupo_relato_);
        coluna_relato->addWidget(rotulo_problemas_conhecidos_);
        lista_problemas_ = new QListWidget(grupo_relato_);
        lista_problemas_->setWordWrap(true);
        lista_problemas_->setMaximumHeight(84);
        coluna_relato->addWidget(lista_problemas_);
        rotulo_problemas_conhecidos_->setBuddy(lista_problemas_);
        relato_status_ = new QLabel(grupo_relato_);
        relato_status_->setWordWrap(true);
        relato_status_->setFrameShape(QFrame::StyledPanel);
        coluna_relato->addWidget(relato_status_);
        raiz->addWidget(grupo_relato_);

        auto *botoes = new QHBoxLayout();
        botao_analisar_ = new QPushButton(central);
        botao_gerar_ = new QPushButton(central);
        botao_gerar_->setStyleSheet(QStringLiteral(
            "QPushButton { font-weight: bold; padding: 8px 18px; }"));
        botao_teste_ = new QPushButton(central);
        botao_salvar_ = new QPushButton(central);
        connect(botao_analisar_, &QPushButton::clicked, this,
                [this] { analisar(); });
        connect(botao_gerar_, &QPushButton::clicked, this, [this] { gerar_gbc(); });
        connect(botao_teste_, &QPushButton::clicked, this,
                [this] { gerar_rom_teste(); });
        connect(botao_salvar_, &QPushButton::clicked, this,
                [this] { salvar_relatorio(); });
        botoes->addWidget(botao_analisar_);
        botoes->addWidget(botao_gerar_);
        botoes->addStretch(1);
        botoes->addWidget(botao_teste_);
        botoes->addWidget(botao_salvar_);
        raiz->addLayout(botoes);

        progresso_ = new QProgressBar(central);
        progresso_->setRange(0, 0);
        progresso_->setTextVisible(false);
        progresso_->hide();
        raiz->addWidget(progresso_);
        rotulo_resumo_ = new QLabel(central);
        raiz->addWidget(rotulo_resumo_);
        resumo_ = new QLabel(central);
        resumo_->setWordWrap(true);
        resumo_->setFrameShape(QFrame::StyledPanel);
        raiz->addWidget(resumo_);
        atalhos_ = new QLabel(central);
        atalhos_->setWordWrap(true);
        raiz->addWidget(atalhos_);
        rotulo_relatorio_ = new QLabel(central);
        raiz->addWidget(rotulo_relatorio_);
        relatorio_ = new QPlainTextEdit(central);
        relatorio_->setReadOnly(true);
        relatorio_->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        raiz->addWidget(relatorio_, 1);

        setCentralWidget(central);
        statusBar();
        rotulo_entrada_->setBuddy(campo_entrada_);
        rotulo_saida_->setBuddy(campo_saida_);
        rotulo_perfil_->setBuddy(combo_perfil_);
        rotulo_hud_->setBuddy(combo_hud_);
        rotulo_paleta_->setBuddy(combo_paleta_);
        rotulo_idioma_->setBuddy(combo_idioma_);
        setTabOrder(botao_manual_, botao_sobre_);
        setTabOrder(botao_sobre_, combo_idioma_);
        setTabOrder(combo_idioma_, campo_entrada_);
        setTabOrder(campo_entrada_, botao_procurar_entrada_);
        setTabOrder(botao_procurar_entrada_, campo_saida_);
        setTabOrder(campo_saida_, botao_procurar_saida_);
        setTabOrder(botao_procurar_saida_, combo_perfil_);
        setTabOrder(combo_perfil_, combo_hud_);
        setTabOrder(combo_hud_, combo_paleta_);
        setTabOrder(combo_paleta_, botao_treinar_rom_);
        setTabOrder(botao_treinar_rom_, botao_relatar_);
        setTabOrder(botao_relatar_, botao_problemas_conhecidos_);
        setTabOrder(botao_problemas_conhecidos_, lista_problemas_);
        setTabOrder(lista_problemas_, botao_analisar_);
        setTabOrder(botao_analisar_, botao_gerar_);
        setTabOrder(botao_gerar_, relatorio_);
        new QShortcut(QKeySequence(QStringLiteral("Ctrl+O")), this,
                      [this] { botao_procurar_entrada_->click(); });
        new QShortcut(QKeySequence(Qt::Key_F5), this, [this] { analisar(); });
        new QShortcut(QKeySequence(QStringLiteral("Ctrl+Return")), this,
                      [this] { gerar_gbc(); });
        new QShortcut(QKeySequence(QStringLiteral("Ctrl+T")), this,
                      [this] { treinar_rede_rom(false); });
        new QShortcut(QKeySequence(QStringLiteral("Ctrl+R")), this,
                      [this] { abrir_dialogo_relato(); });
        new QShortcut(QKeySequence(QStringLiteral("Ctrl+S")), this,
                      [this] { salvar_relatorio(); });
        new QShortcut(QKeySequence(Qt::Key_F1), this,
                      [this] { abrir_manual(); });
        new QShortcut(QKeySequence(QStringLiteral("Shift+F1")), this,
                      [this] { abrir_sobre(); });
        aplicar_idioma();
        atualizar_etapas(false, false);
    }

    // (Re)traduz todos os textos fixos da janela para o idioma atual.
    // O histórico do relatório não é reescrito: é registro do que já
    // aconteceu, e a saída do núcleo continua como veio.
    void aplicar_idioma() {
        rotulo_idioma_->setText(texto(textos().rotulo_idioma));
        botao_manual_->setText(texto(textos().botao_manual));
        botao_manual_->setToolTip(texto(textos().dica_manual));
        botao_manual_->setAccessibleName(texto(textos().botao_manual));
        botao_manual_->setAccessibleDescription(texto(textos().dica_manual));
        botao_sobre_->setText(texto(textos().botao_sobre));
        botao_sobre_->setToolTip(texto(textos().dica_sobre));
        botao_sobre_->setAccessibleName(texto(textos().botao_sobre));
        botao_sobre_->setAccessibleDescription(texto(textos().dica_sobre));
        subtitulo_->setText(texto(textos().subtitulo));
        grupo_->setTitle(texto(textos().grupo_entrada_saida));
        rotulo_entrada_->setText(texto(textos().rotulo_entrada));
        campo_entrada_->setPlaceholderText(texto(textos().dica_entrada));
        botao_procurar_entrada_->setText(texto(textos().procurar));
        rotulo_saida_->setText(texto(textos().rotulo_saida));
        campo_saida_->setPlaceholderText(texto(textos().dica_saida));
        botao_procurar_saida_->setText(texto(textos().procurar));
        opcao_detalhes_->setText(texto(textos().opcao_detalhes));
        rotulo_perfil_->setText(texto(textos().rotulo_perfil));
        definir_texto_item_perfil(QStringLiteral("automatico"),
                                  textos().perfil_automatico);
        definir_texto_item_perfil(QStringLiteral("generico"),
                                  textos().perfil_generico);
        definir_texto_item_perfil(QStringLiteral("arquivo"),
                                  textos().perfil_arquivo);
        combo_perfil_->setToolTip(texto(textos().dica_combo_perfil));
        botao_procurar_perfil_->setText(texto(textos().procurar));
        botao_procurar_perfil_->setToolTip(
            texto(textos().dica_procurar_perfil));
        botao_ver_perfil_->setText(texto(textos().botao_ver_perfil));
        botao_ver_perfil_->setToolTip(texto(textos().dica_ver_perfil));
        botao_exportar_perfil_->setText(texto(textos().botao_exportar_perfil));
        botao_exportar_perfil_->setToolTip(
            texto(textos().dica_exportar_perfil));
        botao_analisar_->setText(texto(textos().botao_analisar));
        botao_gerar_->setText(texto(textos().botao_gerar));
        botao_teste_->setText(texto(textos().botao_teste));
        botao_salvar_->setText(texto(textos().botao_salvar));
        grupo_opcoes_->setTitle(texto(textos().grupo_opcoes));
        rotulo_hud_->setText(texto(textos().rotulo_hud));
        combo_hud_->setToolTip(texto(textos().dica_hud));
        combo_hud_->setAccessibleName(texto(textos().rotulo_hud));
        const QPair<QString, const char *> itens_hud[] = {
            {QStringLiteral("perfil"), textos().hud_perfil},
            {QStringLiteral("automatico"), textos().hud_automatico},
            {QStringLiteral("refluxo"), textos().hud_refluxo},
            {QStringLiteral("faixa-comprimida"), textos().hud_comprimida},
            {QStringLiteral("desligado"), textos().hud_desligado},
        };
        for (const auto &item : itens_hud) {
            for (int i = 0; i < combo_hud_->count(); ++i) {
                if (combo_hud_->itemData(i).toString() == item.first) {
                    combo_hud_->setItemText(i, texto(item.second));
                }
            }
        }
        rotulo_paleta_->setText(texto(textos().rotulo_paleta));
        combo_paleta_->setToolTip(texto(textos().dica_paleta));
        combo_paleta_->setAccessibleName(texto(textos().rotulo_paleta));
        const QPair<QString, const char *> itens_paleta[] = {
            {QStringLiteral("perfil"), textos().paleta_perfil},
            {QStringLiteral("viva-lcd"), textos().paleta_viva},
            {QStringLiteral("fiel"), textos().paleta_fiel},
            {QStringLiteral("legada"), textos().paleta_legada},
        };
        for (const auto &item : itens_paleta) {
            for (int i = 0; i < combo_paleta_->count(); ++i) {
                if (combo_paleta_->itemData(i).toString() == item.first) {
                    combo_paleta_->setItemText(i, texto(item.second));
                }
            }
        }
        grupo_rede_->setTitle(texto(textos().grupo_rede));
        grupo_rede_->setAccessibleName(texto(textos().grupo_rede));
        rede_explicacao_->setText(texto(textos().rede_explicacao));
        botao_treinar_rom_->setText(texto(textos().botao_treinar_rom));
        botao_treinar_rom_->setToolTip(texto(textos().dica_treinar_rom));
        botao_treinar_rom_->setAccessibleName(
            texto(textos().botao_treinar_rom));
        botao_precisao_rede_->setText(texto(textos().botao_precisao_rede));
        botao_precisao_rede_->setToolTip(
            texto(textos().dica_precisao_rede));
        botao_precisao_rede_->setAccessibleName(
            texto(textos().botao_precisao_rede));
        botao_exportar_treinado_->setText(
            texto(textos().botao_exportar_treinado));
        botao_exportar_treinado_->setToolTip(
            texto(textos().dica_exportar_treinado));
        botao_exportar_treinado_->setAccessibleName(
            texto(textos().botao_exportar_treinado));
        botao_importar_treinado_->setText(
            texto(textos().botao_importar_treinado));
        botao_importar_treinado_->setToolTip(
            texto(textos().dica_importar_treinado));
        botao_importar_treinado_->setAccessibleName(
            texto(textos().botao_importar_treinado));
        opcao_autotreino_->setText(texto(textos().opcao_autotreino));
        opcao_autotreino_->setToolTip(texto(textos().dica_autotreino));
        opcao_autotreino_->setAccessibleName(
            texto(textos().opcao_autotreino));
        for (FrenteRedeGui &frente : frentes_rede_) {
            const QString nome = texto(textos().*frente.nome);
            frente.caixa->setText(nome);
            frente.caixa->setToolTip(texto(textos().dica_frente_rede)
                                         .arg(QString::fromLatin1(
                                             frente.chave)));
            frente.caixa->setAccessibleName(
                nome + QStringLiteral(" (rede.") +
                QString::fromLatin1(frente.chave) + QStringLiteral(")"));
            frente.rotulo_precisao->setText(
                frente.precisao.isEmpty()
                    ? texto(textos().rede_sem_precisao)
                    : texto(textos().rede_precisao)
                          .arg(frente.precisao, frente.precisao_regra));
        }
        aplicar_status_rede();
        grupo_relato_->setTitle(texto(textos().grupo_relato));
        grupo_relato_->setAccessibleName(texto(textos().grupo_relato));
        relato_explicacao_->setText(texto(textos().relato_explicacao));
        botao_relatar_->setText(texto(textos().botao_relatar));
        botao_relatar_->setToolTip(texto(textos().dica_relatar));
        botao_relatar_->setAccessibleName(texto(textos().botao_relatar));
        botao_relatar_->setAccessibleDescription(
            texto(textos().dica_relatar));
        botao_problemas_conhecidos_->setText(
            texto(textos().botao_problemas_conhecidos));
        botao_problemas_conhecidos_->setToolTip(
            texto(textos().dica_problemas_conhecidos));
        botao_problemas_conhecidos_->setAccessibleName(
            texto(textos().botao_problemas_conhecidos));
        rotulo_problemas_conhecidos_->setText(
            texto(textos().rotulo_problemas_conhecidos));
        lista_problemas_->setAccessibleName(
            texto(textos().rotulo_problemas_conhecidos));
        renderizar_problemas();
        aplicar_status_relato();
        rotulo_resumo_->setText(texto(textos().rotulo_resumo));
        if (saida_nucleo_.isEmpty()) {
            resumo_->setText(texto(textos().resumo_inicial));
        }
        atalhos_->setText(texto(textos().atalhos));
        rotulo_relatorio_->setText(texto(textos().rotulo_relatorio));
        atualizar_etapas(etapas_analisado_, etapas_gerado_);
        atualizar_rotulo_arquivo_perfil();
        aplicar_status();
    }

    void definir_texto_item_perfil(const QString &valor, const char *bruto) {
        for (int i = 0; i < combo_perfil_->count(); ++i) {
            if (combo_perfil_->itemData(i).toString() == valor) {
                combo_perfil_->setItemText(i, texto(bruto));
                return;
            }
        }
    }

    void ao_mudar_idioma(int indice) {
        const Idioma novo =
            idioma_do_codigo(combo_idioma_->itemData(indice).toString());
        if (novo == idioma_) {
            return;
        }
        idioma_ = novo;
        salvar_idioma(idioma_);
        aplicar_idioma();
        registrar(texto(textos().idioma_alterado));
    }

    static QString com_extensao_gbc(QString caminho) {
        if (!caminho.endsWith(QStringLiteral(".gbc"), Qt::CaseInsensitive)) {
            caminho += QStringLiteral(".gbc");
        }
        return caminho;
    }

    static QString com_extensao_perfil(QString caminho) {
        if (!caminho.endsWith(QStringLiteral(".perfil"), Qt::CaseInsensitive)) {
            caminho += QStringLiteral(".perfil");
        }
        return caminho;
    }

    // Valor do perfil selecionado para a CLI: nome embutido ou, no caso
    // "Arquivo de perfil…", o caminho do .perfil escolhido.
    QString valor_perfil_selecionado() const {
        const QString valor = combo_perfil_->currentData().toString();
        if (valor == QStringLiteral("arquivo")) {
            return caminho_arquivo_perfil_;
        }
        return valor;
    }

    bool perfil_eh_arquivo() const {
        return combo_perfil_->currentData().toString() ==
               QStringLiteral("arquivo");
    }

    // Automático não passa --perfil: é o comportamento de sempre, sem
    // perfil. Qualquer outra escolha vai explícita para o núcleo.
    void adicionar_argumento_perfil(QStringList &argumentos) const {
        if (combo_perfil_->currentData().toString() !=
            QStringLiteral("automatico")) {
            argumentos << QStringLiteral("--perfil")
                       << valor_perfil_selecionado();
        }
    }

    // Português não passa flag nenhuma (comportamento de sempre).
    // Inglês/espanhol passam --idioma en/es de forma tolerante: a GUI
    // não depende da resposta traduzida para funcionar, e o relatório
    // do núcleo segue em pt-BR enquanto a CLI não traduzir.
    void adicionar_argumento_idioma(QStringList &argumentos) const {
        if (idioma_ != Idioma::Portugues) {
            argumentos << QStringLiteral("--idioma")
                       << codigo_do_idioma(idioma_);
        }
    }

    bool validar_perfil() {
        if (!perfil_eh_arquivo()) {
            return true;
        }
        if (caminho_arquivo_perfil_.isEmpty()) {
            QMessageBox::information(
                this, QStringLiteral("nes2gbc"),
                texto(textos().validar_perfil_sem_arquivo));
            return false;
        }
        if (!QFileInfo::exists(caminho_arquivo_perfil_)) {
            QMessageBox::warning(
                this, QStringLiteral("nes2gbc"),
                texto(textos().perfil_nao_existe)
                    .arg(caminho_arquivo_perfil_));
            return false;
        }
        return true;
    }

    void atualizar_rotulo_arquivo_perfil() {
        const bool arquivo = perfil_eh_arquivo();
        botao_procurar_perfil_->setEnabled(arquivo);
        rotulo_arquivo_perfil_->setVisible(arquivo &&
                                           !caminho_arquivo_perfil_.isEmpty());
        if (arquivo && !caminho_arquivo_perfil_.isEmpty()) {
            rotulo_arquivo_perfil_->setText(
                texto(textos().rotulo_arquivo_perfil)
                    .arg(caminho_arquivo_perfil_));
        }
    }

    // Abre o diálogo do .perfil e guarda o caminho. Cancelar mantém o
    // caminho anterior (se houver) e devolve false.
    bool escolher_arquivo_perfil() {
        QString inicial = caminho_arquivo_perfil_;
        if (inicial.isEmpty() && !campo_entrada_->text().trimmed().isEmpty()) {
            inicial = QFileInfo(campo_entrada_->text().trimmed()).absolutePath();
        }
        const QString caminho = QFileDialog::getOpenFileName(
            this, texto(textos().dialogo_escolher_perfil), inicial,
            texto(textos().filtro_perfil));
        if (caminho.isEmpty()) {
            return false;
        }
        caminho_arquivo_perfil_ = caminho;
        definir_status(EstadoStatus::PerfilArquivo, caminho);
        return true;
    }

    void ao_mudar_perfil(int indice) {
        if (combo_perfil_->itemData(indice).toString() ==
            QStringLiteral("arquivo")) {
            if (!escolher_arquivo_perfil()) {
                // Cancelou o diálogo: volta ao perfil anterior em vez de
                // ficar em "Arquivo de perfil…" sem arquivo nenhum.
                QSignalBlocker bloqueio(combo_perfil_);
                combo_perfil_->setCurrentIndex(indice_perfil_anterior_);
                atualizar_rotulo_arquivo_perfil();
                return;
            }
        }
        indice_perfil_anterior_ = indice;
        atualizar_rotulo_arquivo_perfil();
    }

    void sugerir_saida() {
        if (saida_manual_ || campo_entrada_->text().isEmpty()) {
            return;
        }
        QFileInfo info(campo_entrada_->text());
        campo_saida_->setText(info.absolutePath() + "/" + info.completeBaseName() +
                              QStringLiteral(".gbc"));
    }

    void atualizar_etapas(bool analisado, bool gerado) {
        etapas_analisado_ = analisado;
        etapas_gerado_ = gerado;
        auto marca = [](bool feito, bool pendente) {
            return feito ? QStringLiteral("✓") : (pendente ? QStringLiteral("…")
                                                           : QStringLiteral("○"));
        };
        etapas_->setText(
            texto(textos().etapas)
                .arg(marca(campo_entrada_ != nullptr && !campo_entrada_->text().isEmpty(), true),
                     marca(analisado || gerado, false), marca(gerado, false),
                     marca(gerado, false), marca(gerado, false),
                     marca(gerado, false)));
    }

    void registrar(const QString &texto_registro) {
        relatorio_->appendPlainText(texto_registro);
        relatorio_->appendPlainText(QString());
    }

    bool validar_entrada() {
        const QString entrada = campo_entrada_->text().trimmed();
        if (entrada.isEmpty()) {
            QMessageBox::information(this, QStringLiteral("nes2gbc"),
                                     texto(textos().escolha_rom));
            return false;
        }
        if (!QFileInfo::exists(entrada)) {
            QMessageBox::warning(this, QStringLiteral("nes2gbc"),
                                 texto(textos().entrada_nao_existe).arg(entrada));
            return false;
        }
        return true;
    }

    void definir_botoes_habilitados(bool habilitados) {
        botao_analisar_->setEnabled(habilitados);
        botao_gerar_->setEnabled(habilitados);
        botao_teste_->setEnabled(habilitados);
        botao_ver_perfil_->setEnabled(habilitados);
        botao_exportar_perfil_->setEnabled(habilitados);
        combo_perfil_->setEnabled(habilitados);
        botao_treinar_rom_->setEnabled(habilitados);
        botao_precisao_rede_->setEnabled(habilitados);
        botao_exportar_treinado_->setEnabled(habilitados);
        botao_importar_treinado_->setEnabled(habilitados);
        opcao_autotreino_->setEnabled(habilitados);
        botao_relatar_->setEnabled(habilitados);
        botao_problemas_conhecidos_->setEnabled(habilitados);
        for (FrenteRedeGui &frente : frentes_rede_) {
            frente.caixa->setEnabled(habilitados);
        }
        // Trocar de idioma no meio de uma operação fica para depois:
        // o título/status da operação em curso não muda de língua.
        combo_idioma_->setEnabled(habilitados);
        if (habilitados) {
            // O Procurar do .perfil só liga com "Arquivo de perfil…".
            atualizar_rotulo_arquivo_perfil();
        } else {
            botao_procurar_perfil_->setEnabled(false);
        }
    }

    // chave_titulo aponta para o campo da tabela com o título da
    // operação, para o status poder ser re-traduzido.
    void executar_nucleo(const QStringList &argumentos,
                         const char *TextosGui::*chave_titulo,
                         const std::function<void(bool)> &ao_terminar) {
        if (processo_ != nullptr) {
            registrar(texto(textos().operacao_em_andamento));
            return;
        }
        const QString nucleo = localizar_nucleo();
        if (!nucleo.isEmpty()) {
            verificar_versao_nucleo(nucleo);
        }
        if (nucleo.isEmpty()) {
            QMessageBox::critical(
                this, QStringLiteral("nes2gbc"),
                texto(textos().nucleo_nao_encontrado_erro));
            return;
        }
        registrar(QStringLiteral("— ") + texto(textos().*chave_titulo) +
                  QStringLiteral(" —"));
        definir_botoes_habilitados(false);
        progresso_->show();
        saida_nucleo_.clear();
        definir_status(EstadoStatus::Executando, QString(), chave_titulo);

        processo_ = new QProcess(this);
        processo_encerrado_ = false;
        processo_->setProcessChannelMode(QProcess::MergedChannels);
        temporizador_ = new QTimer(this);
        temporizador_->setSingleShot(true);
        temporizador_->setInterval(120000);
        connect(temporizador_, &QTimer::timeout, this, [this] {
            if (processo_ != nullptr) {
                registrar(texto(textos().nucleo_timeout));
                processo_->kill();
            }
        });
        temporizador_->start();
        connect(processo_, &QProcess::errorOccurred, this,
                [this, ao_terminar](QProcess::ProcessError erro) {
                    if (erro != QProcess::FailedToStart || processo_encerrado_) {
                        return;
                    }
                    processo_encerrado_ = true;
                    if (temporizador_ != nullptr) {
                        temporizador_->stop();
                        temporizador_->deleteLater();
                        temporizador_ = nullptr;
                    }
                    registrar(texto(textos().nucleo_nao_iniciou_erro));
                    processo_->deleteLater();
                    processo_ = nullptr;
                    definir_botoes_habilitados(true);
                    progresso_->hide();
                    definir_status(EstadoStatus::NucleoNaoIniciou);
                    ao_terminar(false);
                });
        connect(processo_, &QProcess::readyReadStandardOutput, this, [this] {
            const QString trecho =
                QString::fromUtf8(processo_->readAllStandardOutput());
            saida_nucleo_ += trecho;
            relatorio_->appendPlainText(trecho.trimmed());
        });
        connect(processo_, &QProcess::finished, this,
                [this, ao_terminar](int codigo, QProcess::ExitStatus estado) {
                    if (processo_encerrado_) {
                        return;
                    }
                    processo_encerrado_ = true;
                    if (temporizador_ != nullptr) {
                        temporizador_->stop();
                        temporizador_->deleteLater();
                        temporizador_ = nullptr;
                    }
                    const bool sucesso =
                        estado == QProcess::NormalExit && codigo == 0;
                    processo_->deleteLater();
                    processo_ = nullptr;
                    definir_botoes_habilitados(true);
                    progresso_->hide();
                    atualizar_resumo();
                    analisar_saida_rede();
                    analisar_saida_relato();
                    definir_status(sucesso ? EstadoStatus::Concluido
                                           : EstadoStatus::Erro);
                    registrar(sucesso ? QStringLiteral("[ok]")
                                      : texto(textos().erro_codigo).arg(codigo));
                    ao_terminar(sucesso);
                });
        processo_->start(nucleo, argumentos);
    }

    void adicionar_argumento_hud(QStringList &argumentos) {
        const QString valor = combo_hud_->currentData().toString();
        if (valor != QStringLiteral("perfil")) {
            argumentos << QStringLiteral("--ajuste")
                       << QStringLiteral("apresentacao.hud=") + valor;
        }
        const QString paleta = combo_paleta_->currentData().toString();
        if (paleta != QStringLiteral("perfil")) {
            argumentos << QStringLiteral("--ajuste")
                       << QStringLiteral("apresentacao.paleta=") + paleta;
        }
    }

    void atualizar_resumo() {
        QStringList linhas;
        for (const QString &linha : saida_nucleo_.split(QLatin1Char('\n'))) {
            const QString limpa = linha.trimmed();
            if (limpa.contains(QStringLiteral("perfil"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("apresentacao"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("apresentação"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("limite"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("quadros"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("veredito"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("refluxo"), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("rede."), Qt::CaseInsensitive) ||
                limpa.contains(QStringLiteral("precisao"), Qt::CaseInsensitive)) {
                if (!linhas.contains(limpa)) {
                    linhas << limpa;
                }
            }
            if (linhas.size() >= 8) {
                break;
            }
        }
        if (!linhas.isEmpty()) {
            resumo_->setText(linhas.join(QStringLiteral("\n")));
        }
    }

    void analisar() {
        if (!validar_entrada()) {
            return;
        }
        QStringList argumentos = {QStringLiteral("analisar"),
                                  campo_entrada_->text().trimmed()};
        if (opcao_detalhes_->isChecked()) {
            argumentos << QStringLiteral("--detalhes");
        }
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(argumentos, &TextosGui::titulo_analisando,
                        [this](bool sucesso) { atualizar_etapas(sucesso, false); });
    }

    void gerar_gbc() {
        if (!validar_entrada() || !validar_perfil()) {
            return;
        }
        QString saida = campo_saida_->text().trimmed();
        if (saida.isEmpty()) {
            QMessageBox::information(this, QStringLiteral("nes2gbc"),
                                     texto(textos().escolha_saida));
            return;
        }
        saida = com_extensao_gbc(saida);
        campo_saida_->setText(saida);
        // Caminho atual: máquina semântica (oráculo ⇄ IR ⇄ GBC). O
        // tradutor antigo opcode a opcode ficou só na CLI, sem GUI.
        QStringList argumentos = {QStringLiteral("construir"),
                                  campo_entrada_->text().trimmed(), saida,
                                  QStringLiteral("--semantica")};
        adicionar_argumento_perfil(argumentos);
        adicionar_argumento_hud(argumentos);
        adicionar_argumento_rede(argumentos);
        if (QFileInfo::exists(saida)) {
            const auto resposta = QMessageBox::question(
                this, QStringLiteral("nes2gbc"),
                texto(textos().sobrescrever).arg(saida));
            if (resposta != QMessageBox::Yes) {
                return;
            }
            argumentos << QStringLiteral("--sobrescrever");
        }
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(argumentos, &TextosGui::titulo_gerando,
                        [this, saida](bool sucesso) {
                            atualizar_etapas(true, sucesso);
                            if (sucesso && QFileInfo::exists(saida)) {
                                QMessageBox::information(
                                    this, QStringLiteral("nes2gbc"),
                                    texto(textos().rom_gerado).arg(saida));
                            }
                            // Autotreino incremental: depois do .gbc,
                            // treina para esta ROM e guarda no perfil.
                            // Falha aqui nao desfaz a conversao; a GUI
                            // declara (nucleo ainda sem suporte etc.).
                            if (sucesso && opcao_autotreino_->isChecked()) {
                                treinar_rede_rom(true);
                            }
                        });
    }

    void ver_perfil() {
        if (!validar_entrada() || !validar_perfil()) {
            return;
        }
        // O relatório do núcleo mostra o perfil detectado e a origem de
        // cada decisão, já com o perfil selecionado aplicado.
        QStringList argumentos = {QStringLiteral("perfil"),
                                  campo_entrada_->text().trimmed()};
        adicionar_argumento_perfil(argumentos);
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(argumentos, &TextosGui::titulo_consultando_perfil,
                        [](bool) {});
    }

    void exportar_perfil() {
        if (!validar_entrada()) {
            return;
        }
        const QFileInfo info_rom(campo_entrada_->text().trimmed());
        const QString sugestao = info_rom.absolutePath() + "/" +
                                 info_rom.completeBaseName() +
                                 QStringLiteral(".perfil");
        QString caminho = QFileDialog::getSaveFileName(
            this, texto(textos().dialogo_exportar_perfil), sugestao,
            texto(textos().filtro_perfil_exportar));
        if (caminho.isEmpty()) {
            return;
        }
        caminho = com_extensao_perfil(caminho);
        QStringList argumentos = {QStringLiteral("perfil"),
                                  QStringLiteral("exportar"),
                                  campo_entrada_->text().trimmed(), caminho};
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(
            argumentos, &TextosGui::titulo_exportando_perfil,
            [this, caminho](bool sucesso) {
                if (sucesso) {
                    registrar(texto(textos().perfil_exportado).arg(caminho));
                }
            });
    }

    void gerar_rom_teste() {
        const QString caminho = QFileDialog::getSaveFileName(
            this, texto(textos().dialogo_rom_teste),
            QStringLiteral("teste.nes"), texto(textos().filtro_nes_simples));
        if (caminho.isEmpty()) {
            return;
        }
        QStringList argumentos = {QStringLiteral("gerar-rom-teste"), caminho};
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(argumentos, &TextosGui::titulo_gerando_teste,
                        [this, caminho](bool sucesso) {
                            if (sucesso) {
                                definir_entrada(caminho);
                            }
                        });
    }

    void aplicar_status_rede() {
        QString mensagem = texto(textos().*chave_status_rede_);
        if (mensagem.contains(QStringLiteral("%1"))) {
            mensagem = mensagem.arg(detalhe_status_rede_);
        }
        rede_status_->setText(mensagem);
    }

    void definir_status_rede(const char *TextosGui::*chave,
                             const QString &detalhe = QString()) {
        chave_status_rede_ = chave;
        detalhe_status_rede_ = detalhe;
        aplicar_status_rede();
    }

    // Frente marcada liga nesta conversao pelo que o perfil ja aceita
    // hoje (--ajuste rede.<frente>=sim); desmarcada nao passa nada e
    // vale o perfil. Nenhuma marcada = conversao identica a de sempre.
    void adicionar_argumento_rede(QStringList &argumentos) const {
        bool alguma = false;
        for (const FrenteRedeGui &frente : frentes_rede_) {
            if (frente.caixa->isChecked()) {
                alguma = true;
                argumentos << QStringLiteral("--ajuste")
                           << QStringLiteral("rede.") +
                                  QString::fromLatin1(frente.chave) +
                                  QStringLiteral("=sim");
            }
        }
        if (alguma) {
            argumentos << QStringLiteral("--ajuste")
                       << QStringLiteral("desempenho.rede_neural=sim");
        }
    }

    // Le da saida do nucleo as linhas de precisao por frente no
    // formato do comando `rede` (etapa 14) e a declaracao de volta
    // ao deterministico, se o nucleo a fizer.
    void analisar_saida_rede() {
        static const QRegularExpression padrao(QStringLiteral(
            "rede\\.([a-z_]+):.*precisao ([0-9]+[.,][0-9]+)% "
            "\\(regra ([0-9]+[.,][0-9]+)%\\)"));
        bool caiu = false;
        for (const QString &linha : saida_nucleo_.split(QLatin1Char('\n'))) {
            const QRegularExpressionMatch casamento = padrao.match(linha);
            if (casamento.hasMatch()) {
                for (FrenteRedeGui &frente : frentes_rede_) {
                    if (casamento.captured(1) ==
                        QString::fromLatin1(frente.chave)) {
                        frente.precisao = casamento.captured(2);
                        frente.precisao_regra = casamento.captured(3);
                    }
                }
            }
            const QString minuscula = linha.toLower();
            if (minuscula.contains(QStringLiteral("voltou ao determin")) ||
                minuscula.contains(QStringLiteral("precisao caiu")) ||
                minuscula.contains(QStringLiteral("fallback"))) {
                caiu = true;
            }
        }
        for (FrenteRedeGui &frente : frentes_rede_) {
            if (!frente.precisao.isEmpty()) {
                frente.rotulo_precisao->setText(
                    texto(textos().rede_precisao)
                        .arg(frente.precisao, frente.precisao_regra));
            }
        }
        if (caiu) {
            definir_status_rede(&TextosGui::rede_fallback_declarado);
            registrar(texto(textos().rede_fallback_declarado));
        }
    }

    // Contrato esperado (etapa 15, backend em paralelo):
    //   rede treinar <rom.nes> [--perfil ...] [--idioma en|es]
    // Sem suporte no nucleo, erro claro e nada fingido.
    void treinar_rede_rom(bool automatico) {
        if (!validar_entrada() || !validar_perfil()) {
            return;
        }
        QStringList argumentos = {QStringLiteral("rede"),
                                  QStringLiteral("treinar"),
                                  campo_entrada_->text().trimmed()};
        adicionar_argumento_perfil(argumentos);
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(
            argumentos, &TextosGui::titulo_treinando_rede,
            [this, automatico](bool sucesso) {
                if (sucesso) {
                    definir_status_rede(&TextosGui::rede_treinado_ok);
                    registrar(texto(textos().rede_treinado_ok));
                } else if (automatico) {
                    definir_status_rede(
                        &TextosGui::rede_autotreino_falhou);
                    registrar(texto(textos().rede_autotreino_falhou));
                } else {
                    definir_status_rede(&TextosGui::rede_nao_suportado,
                                        QStringLiteral("rede treinar"));
                    registrar(texto(textos().rede_nao_suportado)
                                  .arg(QStringLiteral("rede treinar")));
                }
            });
    }

    // rede estado <rom.nes>: precisao desta ROM. Se o nucleo ainda
    // nao suportar, cai para o comando `rede` existente (precisao
    // geral do curriculo), declarando que e geral, nao desta ROM.
    void ver_precisao_rede() {
        if (!validar_entrada() || !validar_perfil()) {
            return;
        }
        QStringList argumentos = {QStringLiteral("rede"),
                                  QStringLiteral("estado"),
                                  campo_entrada_->text().trimmed()};
        adicionar_argumento_perfil(argumentos);
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(
            argumentos, &TextosGui::titulo_precisao_rede,
            [this](bool sucesso) {
                if (sucesso) {
                    definir_status_rede(&TextosGui::rede_estado_ok);
                    return;
                }
                registrar(texto(textos().rede_nao_suportado)
                              .arg(QStringLiteral("rede estado")));
                QStringList geral = {QStringLiteral("rede")};
                adicionar_argumento_idioma(geral);
                executar_nucleo(
                    geral, &TextosGui::titulo_precisao_rede,
                    [this](bool sucesso_geral) {
                        if (sucesso_geral) {
                            definir_status_rede(
                                &TextosGui::rede_precisao_geral_nota);
                            registrar(
                                texto(textos().rede_precisao_geral_nota));
                        } else {
                            definir_status_rede(
                                &TextosGui::rede_nao_suportado,
                                QStringLiteral("rede"));
                        }
                    });
            });
    }

    // rede exportar <rom.nes> <saida.perfil>: perfil treinado junto
    // do .perfil. Sem suporte, declara; nao exporta fingindo treino.
    void exportar_treinado() {
        if (!validar_entrada()) {
            return;
        }
        const QFileInfo info_rom(campo_entrada_->text().trimmed());
        const QString sugestao = info_rom.absolutePath() + "/" +
                                 info_rom.completeBaseName() +
                                 QStringLiteral(".perfil");
        QString caminho = QFileDialog::getSaveFileName(
            this, texto(textos().dialogo_exportar_treinado), sugestao,
            texto(textos().filtro_perfil_exportar));
        if (caminho.isEmpty()) {
            return;
        }
        caminho = com_extensao_perfil(caminho);
        QStringList argumentos = {QStringLiteral("rede"),
                                  QStringLiteral("exportar"),
                                  campo_entrada_->text().trimmed(), caminho};
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(
            argumentos, &TextosGui::titulo_exportando_treinado,
            [this, caminho](bool sucesso) {
                if (sucesso) {
                    definir_status_rede(&TextosGui::rede_exportado_ok,
                                        caminho);
                    registrar(
                        texto(textos().rede_exportado_ok).arg(caminho));
                } else {
                    definir_status_rede(&TextosGui::rede_nao_suportado,
                                        QStringLiteral("rede exportar"));
                    registrar(texto(textos().rede_nao_suportado)
                                  .arg(QStringLiteral("rede exportar")));
                }
            });
    }

    // rede importar <rom.nes> <entrada.perfil>: importa o treinado e
    // o seleciona como perfil de arquivo para as proximas conversoes.
    void importar_treinado() {
        if (!validar_entrada()) {
            return;
        }
        const QString caminho = QFileDialog::getOpenFileName(
            this, texto(textos().dialogo_importar_treinado),
            QFileInfo(campo_entrada_->text().trimmed()).absolutePath(),
            texto(textos().filtro_perfil));
        if (caminho.isEmpty()) {
            return;
        }
        QStringList argumentos = {QStringLiteral("rede"),
                                  QStringLiteral("importar"),
                                  campo_entrada_->text().trimmed(), caminho};
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(
            argumentos, &TextosGui::titulo_importando_treinado,
            [this, caminho](bool sucesso) {
                if (sucesso) {
                    caminho_arquivo_perfil_ = caminho;
                    const int indice = combo_perfil_->findData(
                        QStringLiteral("arquivo"));
                    if (indice >= 0) {
                        QSignalBlocker bloqueio(combo_perfil_);
                        combo_perfil_->setCurrentIndex(indice);
                        indice_perfil_anterior_ = indice;
                    }
                    atualizar_rotulo_arquivo_perfil();
                    definir_status_rede(&TextosGui::rede_importado_ok,
                                        caminho);
                    registrar(
                        texto(textos().rede_importado_ok).arg(caminho));
                } else {
                    definir_status_rede(&TextosGui::rede_nao_suportado,
                                        QStringLiteral("rede importar"));
                    registrar(texto(textos().rede_nao_suportado)
                                  .arg(QStringLiteral("rede importar")));
                }
            });
    }


    // ---- Relatar problema nesta ROM (etapa 15) ----
    // Contrato esperado do nucleo (backend em paralelo), declarado
    // tambem no cabecalho deste arquivo:
    //   relato registrar <rom.nes> --categoria <chave>
    //       --descricao <texto> [--momento <texto>]
    //       [--anexo <arquivo>] [--perfil ...] [--idioma en|es]
    //   relato listar <rom.nes> [--perfil ...] [--idioma en|es]
    // chaves: cor|mapa|hud_contador|grafico_buracos|som|lentidao|
    // controle|progressao|travou; saida, uma linha por problema:
    //   problema.<categoria>: estado=relatado|corrigido|
    //       aguardando_reteste <detalhe>
    // Sem suporte, erro claro nos tres idiomas e rascunho mantido.

    QString nome_categoria_relato(const QString &chave) const {
        for (const CategoriaRelatoGui &categoria : categorias_relato_) {
            if (chave == QString::fromLatin1(categoria.chave)) {
                return texto(textos().*categoria.nome);
            }
        }
        return chave; // chave desconhecida do nucleo: mostra como veio
    }

    QString nome_estado_relato(const QString &estado) const {
        if (estado == QStringLiteral("relatado")) {
            return texto(textos().estado_relatado);
        }
        if (estado == QStringLiteral("corrigido")) {
            return texto(textos().estado_corrigido);
        }
        if (estado == QStringLiteral("aguardando_reteste")) {
            return texto(textos().estado_aguardando_reteste);
        }
        return estado;
    }

    void renderizar_problemas() {
        lista_problemas_->clear();
        if (problemas_conhecidos_.empty()) {
            auto *item = new QListWidgetItem(
                texto(textos().relato_lista_vazia), lista_problemas_);
            item->setFlags(Qt::ItemIsEnabled);
            return;
        }
        for (const ProblemaConhecidoGui &problema :
             problemas_conhecidos_) {
            const QString nome = nome_categoria_relato(problema.categoria);
            const QString estado = nome_estado_relato(problema.estado);
            const QString linha =
                problema.detalhe.isEmpty()
                    ? texto(textos().relato_item_sem_detalhe)
                          .arg(nome, estado)
                    : texto(textos().relato_item)
                          .arg(nome, estado, problema.detalhe);
            auto *item = new QListWidgetItem(linha, lista_problemas_);
            item->setToolTip(linha);
        }
    }

    void aplicar_status_relato() {
        QString mensagem = texto(textos().*chave_status_relato_);
        if (mensagem.contains(QStringLiteral("%1"))) {
            mensagem = mensagem.arg(detalhe_status_relato_);
        }
        relato_status_->setText(mensagem);
    }

    void definir_status_relato(const char *TextosGui::*chave,
                               const QString &detalhe = QString()) {
        chave_status_relato_ = chave;
        detalhe_status_relato_ = detalhe;
        aplicar_status_relato();
    }

    // Le da saida do nucleo as linhas "problema.<categoria>:
    // estado=<estado> <detalhe>" (aceita tambem "relato."), venham
    // do relato listar/registrar ou de qualquer relatorio. Na
    // consulta de conhecidos a lista do nucleo substitui a mostrada;
    // fora dela, mescla (mesma categoria+detalhe atualiza o estado).
    void analisar_saida_relato() {
        static const QRegularExpression padrao(QStringLiteral(
            "^\\s*(?:problema|relato)\\.([a-z_]+):\\s*(.*)$"));
        static const QRegularExpression padrao_estado(
            QStringLiteral("estado=([a-z_]+)"));
        std::vector<ProblemaConhecidoGui> lidos;
        for (const QString &linha : saida_nucleo_.split(QLatin1Char('\n'))) {
            const QRegularExpressionMatch casamento = padrao.match(linha);
            if (!casamento.hasMatch()) {
                continue;
            }
            ProblemaConhecidoGui problema;
            problema.categoria = casamento.captured(1);
            QString detalhe = casamento.captured(2).trimmed();
            const QRegularExpressionMatch estado =
                padrao_estado.match(detalhe);
            problema.estado = estado.hasMatch()
                                  ? estado.captured(1)
                                  : QStringLiteral("relatado");
            if (estado.hasMatch()) {
                detalhe.remove(estado.capturedStart(),
                               estado.capturedLength());
            }
            problema.detalhe =
                detalhe.trimmed().remove(QRegularExpression(
                    QStringLiteral("^[\\s\\-—:;]+")));
            lidos.push_back(problema);
        }
        problemas_na_ultima_saida_ = static_cast<int>(lidos.size());
        if (lidos.empty()) {
            return;
        }
        if (aguardando_lista_problemas_) {
            problemas_conhecidos_ = lidos;
        } else {
            for (const ProblemaConhecidoGui &lido : lidos) {
                bool achou = false;
                for (ProblemaConhecidoGui &existente :
                     problemas_conhecidos_) {
                    if (existente.categoria == lido.categoria &&
                        existente.detalhe == lido.detalhe) {
                        existente.estado = lido.estado;
                        achou = true;
                    }
                }
                if (!achou) {
                    problemas_conhecidos_.push_back(lido);
                }
            }
        }
        renderizar_problemas();
    }

    // Formulario do relato. Devolve o dialogo pronto (modal no uso
    // normal; a captura de teste o mostra sem exec).
    QDialog *construir_dialogo_relato() {
        auto *dialogo = new QDialog(this);
        dialogo->setWindowTitle(texto(textos().titulo_dialogo_relato));
        dialogo->setAccessibleName(texto(textos().titulo_dialogo_relato));
        dialogo->setMinimumWidth(560);
        auto *coluna = new QVBoxLayout(dialogo);
        auto *explicacao = new QLabel(dialogo);
        explicacao->setWordWrap(true);
        explicacao->setText(texto(textos().relato_dialogo_explicacao));
        coluna->addWidget(explicacao);
        auto *rom_atual = new QLabel(dialogo);
        rom_atual->setWordWrap(true);
        rom_atual->setText(texto(textos().relato_rom_atual)
                               .arg(campo_entrada_->text().trimmed()));
        coluna->addWidget(rom_atual);

        auto *rotulo_categoria = new QLabel(dialogo);
        rotulo_categoria->setText(texto(textos().rotulo_categoria_relato));
        auto *combo_categoria = new QComboBox(dialogo);
        for (const CategoriaRelatoGui &categoria : categorias_relato_) {
            combo_categoria->addItem(texto(textos().*categoria.nome),
                                     QString::fromLatin1(categoria.chave));
        }
        combo_categoria->setToolTip(texto(textos().dica_categoria_relato));
        combo_categoria->setAccessibleName(
            texto(textos().rotulo_categoria_relato));
        combo_categoria->setAccessibleDescription(
            texto(textos().dica_categoria_relato));
        rotulo_categoria->setBuddy(combo_categoria);
        coluna->addWidget(rotulo_categoria);
        coluna->addWidget(combo_categoria);

        auto *rotulo_momento = new QLabel(dialogo);
        rotulo_momento->setText(texto(textos().rotulo_momento_relato));
        auto *campo_momento = new QLineEdit(dialogo);
        campo_momento->setPlaceholderText(
            texto(textos().exemplo_momento_relato));
        campo_momento->setToolTip(texto(textos().dica_momento_relato));
        campo_momento->setAccessibleName(
            texto(textos().rotulo_momento_relato));
        campo_momento->setAccessibleDescription(
            texto(textos().dica_momento_relato));
        rotulo_momento->setBuddy(campo_momento);
        coluna->addWidget(rotulo_momento);
        coluna->addWidget(campo_momento);

        auto *rotulo_descricao = new QLabel(dialogo);
        rotulo_descricao->setText(texto(textos().rotulo_descricao_relato));
        auto *campo_descricao = new QPlainTextEdit(dialogo);
        campo_descricao->setPlaceholderText(
            texto(textos().exemplo_descricao_relato));
        campo_descricao->setToolTip(texto(textos().dica_descricao_relato));
        campo_descricao->setAccessibleName(
            texto(textos().rotulo_descricao_relato));
        campo_descricao->setAccessibleDescription(
            texto(textos().dica_descricao_relato));
        campo_descricao->setMinimumHeight(96);
        rotulo_descricao->setBuddy(campo_descricao);
        coluna->addWidget(rotulo_descricao);
        coluna->addWidget(campo_descricao);

        auto *rotulo_anexo = new QLabel(dialogo);
        rotulo_anexo->setText(texto(textos().rotulo_anexo_relato));
        auto *linha_anexo = new QHBoxLayout();
        auto *campo_anexo = new QLineEdit(dialogo);
        campo_anexo->setPlaceholderText(
            texto(textos().exemplo_anexo_relato));
        campo_anexo->setToolTip(texto(textos().dica_anexo_relato));
        campo_anexo->setAccessibleName(texto(textos().rotulo_anexo_relato));
        campo_anexo->setAccessibleDescription(
            texto(textos().dica_anexo_relato));
        rotulo_anexo->setBuddy(campo_anexo);
        auto *botao_anexar = new QPushButton(dialogo);
        botao_anexar->setText(texto(textos().botao_anexar_relato));
        botao_anexar->setAccessibleName(texto(textos().botao_anexar_relato));
        auto *botao_limpar = new QPushButton(dialogo);
        botao_limpar->setText(texto(textos().botao_limpar_anexo_relato));
        botao_limpar->setAccessibleName(
            texto(textos().botao_limpar_anexo_relato));
        connect(botao_anexar, &QPushButton::clicked, dialogo,
                [this, dialogo, campo_anexo] {
                    QString inicial = campo_anexo->text().trimmed();
                    if (inicial.isEmpty() &&
                        !campo_entrada_->text().trimmed().isEmpty()) {
                        inicial = QFileInfo(
                                      campo_entrada_->text().trimmed())
                                      .absolutePath();
                    }
                    const QString caminho = QFileDialog::getOpenFileName(
                        dialogo, texto(textos().dialogo_anexar_relato),
                        inicial, texto(textos().filtro_anexo_relato));
                    if (!caminho.isEmpty()) {
                        campo_anexo->setText(caminho);
                    }
                });
        connect(botao_limpar, &QPushButton::clicked, dialogo,
                [campo_anexo] { campo_anexo->clear(); });
        linha_anexo->addWidget(campo_anexo, 1);
        linha_anexo->addWidget(botao_anexar);
        linha_anexo->addWidget(botao_limpar);
        coluna->addWidget(rotulo_anexo);
        coluna->addLayout(linha_anexo);

        // Rascunho de um envio que o nucleo ainda nao aceitou volta
        // preenchido, para reenviar sem redigitar.
        if (tem_rascunho_relato_) {
            const int indice =
                combo_categoria->findData(rascunho_relato_.categoria);
            if (indice >= 0) {
                combo_categoria->setCurrentIndex(indice);
            }
            campo_momento->setText(rascunho_relato_.momento);
            campo_descricao->setPlainText(rascunho_relato_.descricao);
            campo_anexo->setText(rascunho_relato_.anexo);
        }

        auto *linha_botoes = new QHBoxLayout();
        auto *botao_cancelar = new QPushButton(dialogo);
        botao_cancelar->setText(texto(textos().botao_cancelar_relato));
        botao_cancelar->setAccessibleName(
            texto(textos().botao_cancelar_relato));
        auto *botao_enviar = new QPushButton(dialogo);
        botao_enviar->setText(texto(textos().botao_enviar_relato));
        botao_enviar->setAccessibleName(texto(textos().botao_enviar_relato));
        botao_enviar->setDefault(true);
        botao_enviar->setStyleSheet(QStringLiteral(
            "QPushButton { font-weight: bold; padding: 6px 14px; }"));
        connect(botao_cancelar, &QPushButton::clicked, dialogo,
                &QDialog::reject);
        connect(botao_enviar, &QPushButton::clicked, dialogo,
                [this, dialogo, combo_categoria, campo_momento,
                 campo_descricao, campo_anexo] {
                    const QString descricao =
                        campo_descricao->toPlainText().trimmed();
                    if (descricao.isEmpty()) {
                        QMessageBox::information(
                            dialogo, QStringLiteral("nes2gbc"),
                            texto(textos().relato_sem_descricao));
                        campo_descricao->setFocus();
                        return;
                    }
                    const QString anexo = campo_anexo->text().trimmed();
                    if (!anexo.isEmpty() && !QFileInfo::exists(anexo)) {
                        QMessageBox::warning(
                            dialogo, QStringLiteral("nes2gbc"),
                            texto(textos().relato_anexo_nao_existe)
                                .arg(anexo));
                        campo_anexo->setFocus();
                        return;
                    }
                    rascunho_relato_ = {
                        combo_categoria->currentData().toString(),
                        campo_momento->text().trimmed(), descricao, anexo};
                    tem_rascunho_relato_ = true;
                    dialogo->accept();
                    enviar_relato();
                });
        linha_botoes->addStretch(1);
        linha_botoes->addWidget(botao_cancelar);
        linha_botoes->addWidget(botao_enviar);
        coluna->addLayout(linha_botoes);
        dialogo->setTabOrder(combo_categoria, campo_momento);
        dialogo->setTabOrder(campo_momento, campo_descricao);
        dialogo->setTabOrder(campo_descricao, campo_anexo);
        dialogo->setTabOrder(campo_anexo, botao_anexar);
        dialogo->setTabOrder(botao_anexar, botao_enviar);
        combo_categoria->setFocus();
        return dialogo;
    }

    void abrir_dialogo_relato() {
        if (!validar_entrada() || !validar_perfil()) {
            return;
        }
        QDialog *dialogo = construir_dialogo_relato();
        dialogo->exec();
        dialogo->deleteLater();
    }

    // relato registrar <rom.nes> --categoria <chave> --descricao
    // <texto> [--momento ...] [--anexo ...]: guarda o relato como
    // dado rotulado no perfil. Sem suporte, declara que NAO salvou
    // e mantem o rascunho; com sucesso, limpa o rascunho e mostra o
    // problema na lista como relatado (mesmo se o nucleo for seco).
    void enviar_relato() {
        if (!tem_rascunho_relato_ || !validar_entrada() ||
            !validar_perfil()) {
            return;
        }
        const RascunhoRelatoGui relato = rascunho_relato_;
        QStringList argumentos = {QStringLiteral("relato"),
                                  QStringLiteral("registrar"),
                                  campo_entrada_->text().trimmed(),
                                  QStringLiteral("--categoria"),
                                  relato.categoria,
                                  QStringLiteral("--descricao"),
                                  relato.descricao};
        if (!relato.momento.isEmpty()) {
            argumentos << QStringLiteral("--momento") << relato.momento;
        }
        if (!relato.anexo.isEmpty()) {
            argumentos << QStringLiteral("--anexo") << relato.anexo;
        }
        adicionar_argumento_perfil(argumentos);
        adicionar_argumento_idioma(argumentos);
        executar_nucleo(
            argumentos, &TextosGui::titulo_enviando_relato,
            [this, relato](bool sucesso) {
                if (sucesso) {
                    tem_rascunho_relato_ = false;
                    rascunho_relato_ = RascunhoRelatoGui();
                    if (problemas_na_ultima_saida_ == 0) {
                        ProblemaConhecidoGui problema;
                        problema.categoria = relato.categoria;
                        problema.estado = QStringLiteral("relatado");
                        problema.detalhe = relato.momento.isEmpty()
                                               ? relato.descricao
                                               : relato.momento +
                                                     QStringLiteral(" — ") +
                                                     relato.descricao;
                        problemas_conhecidos_.push_back(problema);
                        renderizar_problemas();
                    }
                    definir_status_relato(
                        &TextosGui::relato_enviado_ok,
                        nome_categoria_relato(relato.categoria));
                    registrar(texto(textos().relato_enviado_ok)
                                  .arg(nome_categoria_relato(
                                      relato.categoria)));
                } else {
                    definir_status_relato(
                        &TextosGui::relato_nao_suportado,
                        QStringLiteral("relato registrar"));
                    registrar(texto(textos().relato_nao_suportado)
                                  .arg(QStringLiteral("relato registrar")));
                    QMessageBox::warning(
                        this, QStringLiteral("nes2gbc"),
                        texto(textos().relato_nao_suportado)
                            .arg(QStringLiteral("relato registrar")));
                }
            });
    }

    // relato listar <rom.nes>: problemas conhecidos e estado de cada
    // um. Sem suporte, declara; a lista mostrada nao e inventada.
    void listar_problemas() {
        if (!validar_entrada() || !validar_perfil()) {
            return;
        }
        QStringList argumentos = {QStringLiteral("relato"),
                                  QStringLiteral("listar"),
                                  campo_entrada_->text().trimmed()};
        adicionar_argumento_perfil(argumentos);
        adicionar_argumento_idioma(argumentos);
        aguardando_lista_problemas_ = true;
        executar_nucleo(
            argumentos, &TextosGui::titulo_listando_problemas,
            [this](bool sucesso) {
                aguardando_lista_problemas_ = false;
                if (!sucesso) {
                    definir_status_relato(
                        &TextosGui::relato_listar_nao_suportado,
                        QStringLiteral("relato listar"));
                    registrar(texto(textos().relato_listar_nao_suportado)
                                  .arg(QStringLiteral("relato listar")));
                    return;
                }
                if (problemas_na_ultima_saida_ == 0) {
                    problemas_conhecidos_.clear();
                    renderizar_problemas();
                    definir_status_relato(
                        &TextosGui::relato_lista_vazia_nucleo);
                    registrar(texto(textos().relato_lista_vazia_nucleo));
                } else {
                    definir_status_relato(
                        &TextosGui::relato_lista_atualizada,
                        QString::number(
                            static_cast<int>(problemas_conhecidos_.size())));
                }
            });
    }

    // ---- Sobre e Manual (etapa 15) ----

    void abrir_sobre() {
        QDialog *dialogo = construir_dialogo_sobre();
        dialogo->setAttribute(Qt::WA_DeleteOnClose);
        dialogo->exec();
    }

    void abrir_manual() {
        QDialog *dialogo = construir_dialogo_manual();
        dialogo->setAttribute(Qt::WA_DeleteOnClose);
        dialogo->exec();
    }

    // Rótulo com link clicável (abre o navegador/cliente de e-mail
    // padrão). Só URLs constantes do projeto entram aqui.
    static QLabel *rotulo_com_link(QWidget *pai, const QString &url,
                                   const QString &rotulo) {
        auto *link = new QLabel(pai);
        link->setTextFormat(Qt::RichText);
        link->setOpenExternalLinks(true);
        link->setTextInteractionFlags(Qt::TextBrowserInteraction);
        link->setWordWrap(true);
        link->setText(QStringLiteral("<a href=\"%1\">%2</a>")
                          .arg(url, rotulo.toHtmlEscaped()));
        link->setToolTip(url);
        link->setAccessibleName(rotulo);
        return link;
    }

    static QLabel *rotulo_texto(QWidget *pai, const QString &conteudo,
                                bool negrito = false, int tamanho = 0) {
        auto *rotulo = new QLabel(pai);
        rotulo->setWordWrap(true);
        rotulo->setText(conteudo);
        if (negrito || tamanho > 0) {
            QFont fonte = rotulo->font();
            fonte.setBold(negrito);
            if (tamanho > 0) {
                fonte.setPointSize(tamanho);
            }
            rotulo->setFont(fonte);
        }
        return rotulo;
    }

    // Sobre: identidade completa do projeto numa tela só — nome,
    // versão (fonte única VERSAO_NES2GBC), desenvolvedor, e-mail e
    // repositório clicáveis, licença GPL v3 com link e resumo, origem
    // do código e o aviso de que a licença não cobre os ROMs.
    QDialog *construir_dialogo_sobre() {
        auto *dialogo = new QDialog(this);
        dialogo->setWindowTitle(texto(textos().titulo_dialogo_sobre));
        dialogo->setAccessibleName(texto(textos().titulo_dialogo_sobre));
        dialogo->setMinimumWidth(620);
        dialogo->resize(700, 800);
        auto *coluna = new QVBoxLayout(dialogo);
        coluna->setContentsMargins(18, 16, 18, 14);
        coluna->setSpacing(10);
        // Conteúdo rolável: em tela pequena ou com fonte maior, nada
        // do Sobre fica cortado atrás do botão Fechar.
        auto *rolagem = new QScrollArea(dialogo);
        rolagem->setWidgetResizable(true);
        rolagem->setFrameShape(QFrame::NoFrame);
        auto *conteudo = new QWidget(rolagem);
        auto *conteudo_layout = new QVBoxLayout(conteudo);
        conteudo_layout->setContentsMargins(0, 0, 8, 0);
        conteudo_layout->setSpacing(10);
        rolagem->setWidget(conteudo);
        coluna->addWidget(rolagem, 1);

        auto *cabecalho = new QHBoxLayout();
        auto *icone = new QLabel(dialogo);
        icone->setPixmap(windowIcon().pixmap(56, 56));
        cabecalho->addWidget(icone);
        auto *nome_e_versao = new QVBoxLayout();
        nome_e_versao->addWidget(
            rotulo_texto(dialogo, QStringLiteral("nes2gbc"), true, 20));
        nome_e_versao->addWidget(rotulo_texto(
            dialogo, texto(textos().sobre_versao)
                         .arg(VERSAO_NES2GBC,
                              QString::number(ETAPA_NES2GBC))));
        cabecalho->addLayout(nome_e_versao);
        cabecalho->addStretch(1);
        conteudo_layout->addLayout(cabecalho);

        conteudo_layout->addWidget(
            rotulo_texto(dialogo, texto(textos().sobre_descricao)));

        auto *identidade = new QFormLayout();
        identidade->setHorizontalSpacing(12);
        identidade->addRow(
            rotulo_texto(dialogo, texto(textos().sobre_desenvolvedor), true),
            rotulo_texto(dialogo, NOME_DESENVOLVEDOR));
        identidade->addRow(
            rotulo_texto(dialogo, texto(textos().sobre_email), true),
            rotulo_com_link(dialogo,
                            QStringLiteral("mailto:") + EMAIL_DESENVOLVEDOR,
                            EMAIL_DESENVOLVEDOR));
        identidade->addRow(
            rotulo_texto(dialogo, texto(textos().sobre_repositorio), true),
            rotulo_com_link(dialogo, URL_REPOSITORIO, URL_REPOSITORIO));
        conteudo_layout->addLayout(identidade);

        conteudo_layout->addWidget(rotulo_texto(
            dialogo, texto(textos().sobre_licenca_titulo), true, 13));
        auto *licenca = new QLabel(dialogo);
        licenca->setWordWrap(true);
        licenca->setTextFormat(Qt::RichText);
        licenca->setOpenExternalLinks(true);
        licenca->setTextInteractionFlags(Qt::TextBrowserInteraction);
        licenca->setText(texto(textos().sobre_licenca_texto)
                             .toHtmlEscaped()
                             .arg(QStringLiteral("<a href=\"%1\">%1</a>")
                                      .arg(URL_LICENCA)));
        conteudo_layout->addWidget(licenca);

        conteudo_layout->addWidget(rotulo_texto(
            dialogo, texto(textos().sobre_origem_titulo), true, 13));
        conteudo_layout->addWidget(
            rotulo_texto(dialogo, texto(textos().sobre_origem_texto)));

        auto *aviso = rotulo_texto(dialogo, texto(textos().sobre_aviso_roms));
        aviso->setFrameShape(QFrame::StyledPanel);
        aviso->setContentsMargins(8, 6, 8, 6);
        conteudo_layout->addWidget(aviso);

        auto *linha_botoes = new QHBoxLayout();
        auto *botao_fechar = new QPushButton(dialogo);
        botao_fechar->setText(texto(textos().botao_fechar));
        botao_fechar->setAccessibleName(texto(textos().botao_fechar));
        botao_fechar->setDefault(true);
        connect(botao_fechar, &QPushButton::clicked, dialogo,
                &QDialog::accept);
        linha_botoes->addStretch(1);
        linha_botoes->addWidget(botao_fechar);
        coluna->addLayout(linha_botoes);
        return dialogo;
    }

    // Manual embutido e offline: índice de seções à esquerda, texto
    // completo à direita e busca simples (próxima ocorrência, com
    // volta ao início). Nenhum link externo: funciona sem internet.
    QDialog *construir_dialogo_manual() {
        auto *dialogo = new QDialog(this);
        dialogo->setWindowTitle(texto(textos().titulo_dialogo_manual));
        dialogo->setAccessibleName(texto(textos().titulo_dialogo_manual));
        dialogo->setMinimumSize(760, 540);
        dialogo->resize(960, 700);
        auto *coluna = new QVBoxLayout(dialogo);
        coluna->setContentsMargins(18, 16, 18, 14);
        coluna->setSpacing(10);

        coluna->addWidget(rotulo_texto(
            dialogo, texto(textos().manual_introducao)
                         .arg(VERSAO_NES2GBC,
                              QString::number(ETAPA_NES2GBC))));

        auto *linha_busca = new QHBoxLayout();
        auto *rotulo_busca =
            rotulo_texto(dialogo, texto(textos().rotulo_busca_manual));
        auto *campo_busca = new QLineEdit(dialogo);
        campo_busca->setPlaceholderText(texto(textos().dica_busca_manual));
        campo_busca->setAccessibleName(texto(textos().rotulo_busca_manual));
        campo_busca->setAccessibleDescription(
            texto(textos().dica_busca_manual));
        rotulo_busca->setBuddy(campo_busca);
        auto *botao_buscar = new QPushButton(dialogo);
        botao_buscar->setText(texto(textos().botao_buscar_manual));
        botao_buscar->setAccessibleName(texto(textos().botao_buscar_manual));
        linha_busca->addWidget(rotulo_busca);
        linha_busca->addWidget(campo_busca, 1);
        linha_busca->addWidget(botao_buscar);
        coluna->addLayout(linha_busca);

        auto *linha_conteudo = new QHBoxLayout();
        auto *indice = new QListWidget(dialogo);
        indice->setAccessibleName(texto(textos().manual_secoes));
        indice->setWordWrap(true);
        indice->setMinimumWidth(220);
        indice->setMaximumWidth(300);
        auto *texto_manual = new QTextBrowser(dialogo);
        texto_manual->setReadOnly(true);
        texto_manual->setOpenExternalLinks(false);
        texto_manual->setAccessibleName(
            texto(textos().titulo_dialogo_manual));

        // Texto completo numa peça só, guardando onde cada seção
        // começa para o índice rolar até ela.
        QString completo;
        std::vector<int> inicios;
        for (const SecaoManualGui &secao : secoes_manual_) {
            indice->addItem(texto(textos().*secao.titulo));
            inicios.push_back(static_cast<int>(completo.size()));
            completo += texto(textos().*secao.titulo);
            completo += QStringLiteral("\n\n");
            completo += texto(textos().*secao.corpo);
            completo += QStringLiteral("\n\n");
        }
        texto_manual->setPlainText(completo);
        connect(indice, &QListWidget::currentRowChanged, dialogo,
                [texto_manual, inicios](int linha) {
                    if (linha < 0 ||
                        linha >= static_cast<int>(inicios.size())) {
                        return;
                    }
                    QTextCursor cursor = texto_manual->textCursor();
                    cursor.setPosition(inicios[static_cast<size_t>(linha)]);
                    texto_manual->setTextCursor(cursor);
                    texto_manual->ensureCursorVisible();
                });
        indice->setCurrentRow(0);

        linha_conteudo->addWidget(indice);
        linha_conteudo->addWidget(texto_manual, 1);
        coluna->addLayout(linha_conteudo, 1);

        auto *estado_busca = new QLabel(dialogo);
        estado_busca->setWordWrap(true);
        coluna->addWidget(estado_busca);

        const auto buscar = [this, campo_busca, texto_manual, estado_busca] {
            const QString termo = campo_busca->text().trimmed();
            if (termo.isEmpty()) {
                estado_busca->clear();
                return;
            }
            QTextCursor cursor = texto_manual->textCursor();
            QTextCursor achado =
                texto_manual->document()->find(termo, cursor);
            if (achado.isNull()) {
                // Volta ao início: buscar de novo acha a primeira.
                achado = texto_manual->document()->find(
                    termo, QTextCursor(texto_manual->document()));
            }
            if (achado.isNull()) {
                estado_busca->setText(
                    texto(textos().manual_busca_nao_encontrada));
                return;
            }
            estado_busca->clear();
            texto_manual->setTextCursor(achado);
            texto_manual->ensureCursorVisible();
        };
        connect(botao_buscar, &QPushButton::clicked, dialogo, buscar);
        connect(campo_busca, &QLineEdit::returnPressed, dialogo, buscar);

        auto *linha_botoes = new QHBoxLayout();
        auto *botao_fechar = new QPushButton(dialogo);
        botao_fechar->setText(texto(textos().botao_fechar));
        botao_fechar->setAccessibleName(texto(textos().botao_fechar));
        connect(botao_fechar, &QPushButton::clicked, dialogo,
                &QDialog::accept);
        linha_botoes->addStretch(1);
        linha_botoes->addWidget(botao_fechar);
        coluna->addLayout(linha_botoes);
        campo_busca->setFocus();
        return dialogo;
    }

    void salvar_relatorio() {
        const QString caminho = QFileDialog::getSaveFileName(
            this, texto(textos().dialogo_salvar_relatorio),
            QStringLiteral("relatorio.txt"), texto(textos().filtro_texto));
        if (caminho.isEmpty()) {
            return;
        }
        QFile arquivo(caminho);
        if (!arquivo.open(QIODevice::WriteOnly | QIODevice::Text)) {
            QMessageBox::warning(
                this, QStringLiteral("nes2gbc"),
                texto(textos().nao_consegui_escrever).arg(caminho));
            return;
        }
        arquivo.write(relatorio_->toPlainText().toUtf8());
        definir_status(EstadoStatus::RelatorioSalvo, caminho);
    }
};

} // namespace

int main(int argc, char *argv[]) {
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("nes2gbc"));
    QApplication::setOrganizationName(QStringLiteral("nes2gbc"));
    QApplication::setApplicationVersion(VERSAO_NES2GBC);

    JanelaPrincipal janela;
    QString captura;
    QString captura_relato;
    QString captura_sobre;
    QString captura_manual;
    const QStringList argumentos = app.arguments();
    for (int i = 1; i + 1 < argumentos.size(); i += 2) {
        if (argumentos[i] == QStringLiteral("--entrada")) {
            janela.definir_entrada(argumentos[i + 1]);
        } else if (argumentos[i] == QStringLiteral("--saida")) {
            janela.definir_saida(argumentos[i + 1]);
        } else if (argumentos[i] == QStringLiteral("--captura")) {
            captura = argumentos[i + 1];
        } else if (argumentos[i] ==
                   QStringLiteral("--captura-relato")) {
            captura_relato = argumentos[i + 1];
        } else if (argumentos[i] ==
                   QStringLiteral("--captura-sobre")) {
            captura_sobre = argumentos[i + 1];
        } else if (argumentos[i] ==
                   QStringLiteral("--captura-manual")) {
            captura_manual = argumentos[i + 1];
        }
    }
    janela.show();
    // Modo de teste: abre um diálogo e captura ele, para conferir o
    // conteúdo sem precisar de tela (offscreen).
    const auto capturar_dialogo = [&app, &janela](
                                      const QString &destino,
                                      void (JanelaPrincipal::*mostrar)()) {
        if (destino.isEmpty()) {
            return;
        }
        QTimer::singleShot(400, &app, [&app, &janela, destino, mostrar] {
            (janela.*mostrar)();
            QTimer::singleShot(400, &app, [destino] {
                QWidget *dialogo = QApplication::activeModalWidget();
                if (dialogo == nullptr) {
                    for (QWidget *janela_topo :
                         QApplication::topLevelWidgets()) {
                        if (qobject_cast<QDialog *>(janela_topo) !=
                                nullptr &&
                            janela_topo->isVisible()) {
                            dialogo = janela_topo;
                        }
                    }
                }
                if (dialogo != nullptr) {
                    dialogo->grab().save(destino);
                }
                QApplication::quit();
            });
        });
    };
    capturar_dialogo(captura_relato,
                     &JanelaPrincipal::mostrar_dialogo_relato_para_captura);
    capturar_dialogo(captura_sobre,
                     &JanelaPrincipal::mostrar_dialogo_sobre_para_captura);
    capturar_dialogo(captura_manual,
                     &JanelaPrincipal::mostrar_dialogo_manual_para_captura);
    if (!captura.isEmpty()) {
        // Modo de teste: renderiza a janela e salva uma captura, para
        // conferir a interface sem precisar de tela (offscreen).
        QTimer::singleShot(400, &app, [&janela, captura] {
            janela.grab().save(captura);
            QApplication::quit();
        });
    }
    return app.exec();
}
