// nes2gbc — interface gráfica Qt 6.
//
// A GUI é a porta de entrada do projeto: ROM de NES entra, ROM de Game
// Boy Color sai. Todo o trabalho pesado fica no núcleo Rust (executável
// `nes2gbc` ao lado da GUI), chamado via QProcess; a interface só coleta
// caminhos/opções, mostra o relatório e o estado de cada etapa.
//
// Estado honesto dos marcos: analisar já funciona (M0/M1). Gerar o .gbc
// chama o núcleo, que valida e analisa, mas ainda para com erro claro
// enquanto IR (M2), backend SM83/runtime (M3) e shim de PPU (M4) não
// existem — nenhum .gbc falso é criado. Quando esses marcos chegarem, o
// mesmo botão passa a produzir o arquivo, sem mudar a GUI.

#include <QApplication>
#include <QCheckBox>
#include <QDir>
#include <QFile>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QFileDialog>
#include <QFileInfo>
#include <QFontDatabase>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QMainWindow>
#include <QMessageBox>
#include <QMimeData>
#include <QPlainTextEdit>
#include <QProcess>
#include <QPushButton>
#include <QStandardPaths>
#include <QStatusBar>
#include <QTimer>
#include <QUrl>
#include <QVBoxLayout>
#include <QWidget>

#include <functional>

namespace {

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
        setWindowTitle(QStringLiteral("nes2gbc — NES → Game Boy Color"));
        resize(880, 640);
        setAcceptDrops(true);
        montar_interface();
        registrar(QStringLiteral(
            "Bem-vindo ao nes2gbc. Escolha um ROM de NES (.nes), confira onde o "
            "ROM de Game Boy Color (.gbc) vai sair e clique em Analisar ou em "
            "Gerar ROM .gbc.\n"
            "Você também pode arrastar o arquivo .nes para esta janela. "
            "Nesta versão: mapper 0 (NROM), vídeo e joypad funcionais, "
            "som de pulso aproximado."));
        const QString nucleo = localizar_nucleo();
        if (nucleo.isEmpty()) {
            registrar(QStringLiteral(
                "AVISO: núcleo Rust (executável nes2gbc) não encontrado ao lado "
                "da GUI nem no PATH. Compile com o script em ferramentas/ ou "
                "aponte a variável NES2GBC_NUCLEO para o executável."));
            statusBar()->showMessage(QStringLiteral("Núcleo não encontrado"));
        } else {
            statusBar()->showMessage(QStringLiteral("Núcleo: ") + nucleo);
        }
    }

    void definir_entrada(const QString &caminho) {
        campo_entrada_->setText(caminho);
        sugerir_saida();
        atualizar_etapas(false, false);
    }

    void definir_saida(const QString &caminho) {
        saida_manual_ = true;
        campo_saida_->setText(caminho);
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
                registrar(QStringLiteral("ROM de entrada: ") + caminho);
                evento->acceptProposedAction();
                return;
            }
        }
        registrar(QStringLiteral("Arraste um arquivo .nes, por favor."));
    }

private:
    QLineEdit *campo_entrada_ = nullptr;
    QLineEdit *campo_saida_ = nullptr;
    QCheckBox *opcao_detalhes_ = nullptr;
    QPushButton *botao_analisar_ = nullptr;
    QPushButton *botao_gerar_ = nullptr;
    QPushButton *botao_teste_ = nullptr;
    QPlainTextEdit *relatorio_ = nullptr;
    QLabel *etapas_ = nullptr;
    QProcess *processo_ = nullptr;
    bool saida_manual_ = false;

    void montar_interface() {
        auto *central = new QWidget(this);
        auto *raiz = new QVBoxLayout(central);
        raiz->setContentsMargins(18, 16, 18, 14);
        raiz->setSpacing(12);

        auto *titulo = new QLabel(QStringLiteral("nes2gbc"), central);
        QFont fonte_titulo = titulo->font();
        fonte_titulo.setPointSize(22);
        fonte_titulo.setBold(true);
        titulo->setFont(fonte_titulo);
        raiz->addWidget(titulo);

        auto *subtitulo = new QLabel(
            QStringLiteral("Recompilador estático de NES para Game Boy Color — "
                           "o ROM entra, o .gbc sai."),
            central);
        subtitulo->setWordWrap(true);
        raiz->addWidget(subtitulo);

        etapas_ = new QLabel(central);
        etapas_->setWordWrap(true);
        atualizar_etapas(false, false);
        raiz->addWidget(etapas_);

        auto *grupo = new QGroupBox(QStringLiteral("Entrada e saída"), central);
        auto *grade = new QVBoxLayout(grupo);

        auto linha_campo = [&](const QString &rotulo, QLineEdit *&campo,
                               const QString &dica, auto ao_clicar) {
            auto *linha = new QHBoxLayout();
            auto *texto = new QLabel(rotulo, grupo);
            texto->setMinimumWidth(150);
            campo = new QLineEdit(grupo);
            campo->setPlaceholderText(dica);
            auto *botao = new QPushButton(QStringLiteral("Procurar…"), grupo);
            connect(botao, &QPushButton::clicked, this, ao_clicar);
            linha->addWidget(texto);
            linha->addWidget(campo, 1);
            linha->addWidget(botao);
            grade->addLayout(linha);
        };

        linha_campo(QStringLiteral("ROM de NES (entrada):"), campo_entrada_,
                    QStringLiteral("Caminho do arquivo .nes"), [this] {
                        const QString caminho = QFileDialog::getOpenFileName(
                            this, QStringLiteral("Escolher ROM de NES"), QString(),
                            QStringLiteral("ROM de NES (*.nes);;Todos os arquivos (*)"));
                        if (!caminho.isEmpty()) {
                            definir_entrada(caminho);
                        }
                    });
        linha_campo(QStringLiteral("ROM .gbc (saída):"), campo_saida_,
                    QStringLiteral("Onde o ROM de Game Boy Color será gerado"),
                    [this] {
                        const QString caminho = QFileDialog::getSaveFileName(
                            this, QStringLiteral("Onde gerar o ROM .gbc"),
                            campo_saida_->text(),
                            QStringLiteral("ROM de Game Boy Color (*.gbc)"));
                        if (!caminho.isEmpty()) {
                            definir_saida(com_extensao_gbc(caminho));
                        }
                    });
        connect(campo_saida_, &QLineEdit::textEdited, this,
                [this](const QString &) { saida_manual_ = true; });

        opcao_detalhes_ = new QCheckBox(
            QStringLiteral("Relatório detalhado (funções, blocos e instruções)"), grupo);
        opcao_detalhes_->setChecked(true);
        grade->addWidget(opcao_detalhes_);
        raiz->addWidget(grupo);

        auto *botoes = new QHBoxLayout();
        botao_analisar_ = new QPushButton(QStringLiteral("Analisar ROM"), central);
        botao_gerar_ = new QPushButton(QStringLiteral("Gerar ROM .gbc"), central);
        botao_gerar_->setStyleSheet(QStringLiteral(
            "QPushButton { font-weight: bold; padding: 8px 18px; }"));
        botao_teste_ =
            new QPushButton(QStringLiteral("Gerar ROM sintética de teste…"), central);
        auto *botao_salvar =
            new QPushButton(QStringLiteral("Salvar relatório…"), central);
        connect(botao_analisar_, &QPushButton::clicked, this,
                [this] { analisar(); });
        connect(botao_gerar_, &QPushButton::clicked, this, [this] { gerar_gbc(); });
        connect(botao_teste_, &QPushButton::clicked, this,
                [this] { gerar_rom_teste(); });
        connect(botao_salvar, &QPushButton::clicked, this,
                [this] { salvar_relatorio(); });
        botoes->addWidget(botao_analisar_);
        botoes->addWidget(botao_gerar_);
        botoes->addStretch(1);
        botoes->addWidget(botao_teste_);
        botoes->addWidget(botao_salvar);
        raiz->addLayout(botoes);

        auto *rotulo_relatorio = new QLabel(QStringLiteral("Relatório"), central);
        raiz->addWidget(rotulo_relatorio);
        relatorio_ = new QPlainTextEdit(central);
        relatorio_->setReadOnly(true);
        relatorio_->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
        raiz->addWidget(relatorio_, 1);

        setCentralWidget(central);
        statusBar();
    }

    static QString com_extensao_gbc(QString caminho) {
        if (!caminho.endsWith(QStringLiteral(".gbc"), Qt::CaseInsensitive)) {
            caminho += QStringLiteral(".gbc");
        }
        return caminho;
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
        auto marca = [](bool feito, bool pendente) {
            return feito ? QStringLiteral("✓") : (pendente ? QStringLiteral("…")
                                                           : QStringLiteral("○"));
        };
        etapas_->setText(
            QStringLiteral("Etapas:  %1 Entrada .nes   %2 Análise e descoberta (M0/M1)   "
                           "%3 IR (M2)   %4 Backend SM83 + runtime (M3)   "
                           "%5 Vídeo/joypad (M4)   %6 Saída .gbc")
                .arg(marca(campo_entrada_ != nullptr && !campo_entrada_->text().isEmpty(), true),
                     marca(analisado || gerado, false), marca(gerado, false),
                     marca(gerado, false), marca(gerado, false),
                     marca(gerado, false)));
    }

    void registrar(const QString &texto) {
        relatorio_->appendPlainText(texto);
        relatorio_->appendPlainText(QString());
    }

    bool validar_entrada() {
        const QString entrada = campo_entrada_->text().trimmed();
        if (entrada.isEmpty()) {
            QMessageBox::information(this, QStringLiteral("nes2gbc"),
                                     QStringLiteral("Escolha primeiro o ROM de NES (.nes)."));
            return false;
        }
        if (!QFileInfo::exists(entrada)) {
            QMessageBox::warning(this, QStringLiteral("nes2gbc"),
                                 QStringLiteral("O arquivo de entrada não existe:\n") + entrada);
            return false;
        }
        return true;
    }

    void executar_nucleo(const QStringList &argumentos, const QString &titulo,
                         const std::function<void(bool)> &ao_terminar) {
        if (processo_ != nullptr) {
            registrar(QStringLiteral("Já há uma operação em andamento; espere terminar."));
            return;
        }
        const QString nucleo = localizar_nucleo();
        if (nucleo.isEmpty()) {
            QMessageBox::critical(
                this, QStringLiteral("nes2gbc"),
                QStringLiteral("Núcleo Rust (executável nes2gbc) não encontrado.\n"
                               "Compile tudo com o script em ferramentas/ ou aponte "
                               "NES2GBC_NUCLEO para o executável."));
            return;
        }
        registrar(QStringLiteral("— ") + titulo + QStringLiteral(" —"));
        botao_analisar_->setEnabled(false);
        botao_gerar_->setEnabled(false);
        botao_teste_->setEnabled(false);
        statusBar()->showMessage(titulo + QStringLiteral("…"));

        processo_ = new QProcess(this);
        processo_->setProcessChannelMode(QProcess::MergedChannels);
        connect(processo_, &QProcess::readyReadStandardOutput, this, [this] {
            relatorio_->appendPlainText(
                QString::fromUtf8(processo_->readAllStandardOutput()).trimmed());
        });
        connect(processo_, &QProcess::finished, this,
                [this, ao_terminar](int codigo, QProcess::ExitStatus estado) {
                    const bool sucesso =
                        estado == QProcess::NormalExit && codigo == 0;
                    processo_->deleteLater();
                    processo_ = nullptr;
                    botao_analisar_->setEnabled(true);
                    botao_gerar_->setEnabled(true);
                    botao_teste_->setEnabled(true);
                    statusBar()->showMessage(sucesso ? QStringLiteral("Concluído")
                                                     : QStringLiteral("Terminou com erro"));
                    registrar(sucesso ? QStringLiteral("[ok]")
                                      : QStringLiteral("[erro] código %1").arg(codigo));
                    ao_terminar(sucesso);
                });
        processo_->start(nucleo, argumentos);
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
        executar_nucleo(argumentos, QStringLiteral("Analisando o ROM"),
                        [this](bool sucesso) { atualizar_etapas(sucesso, false); });
    }

    void gerar_gbc() {
        if (!validar_entrada()) {
            return;
        }
        QString saida = campo_saida_->text().trimmed();
        if (saida.isEmpty()) {
            QMessageBox::information(
                this, QStringLiteral("nes2gbc"),
                QStringLiteral("Escolha onde o ROM .gbc será gerado."));
            return;
        }
        saida = com_extensao_gbc(saida);
        campo_saida_->setText(saida);
        QStringList argumentos = {QStringLiteral("construir"),
                                  campo_entrada_->text().trimmed(), saida};
        if (QFileInfo::exists(saida)) {
            const auto resposta = QMessageBox::question(
                this, QStringLiteral("nes2gbc"),
                QStringLiteral("Já existe um arquivo em:\n%1\n\nSobrescrever?")
                    .arg(saida));
            if (resposta != QMessageBox::Yes) {
                return;
            }
            argumentos << QStringLiteral("--sobrescrever");
        }
        executar_nucleo(argumentos, QStringLiteral("Gerando o ROM .gbc"),
                        [this, saida](bool sucesso) {
                            atualizar_etapas(true, sucesso);
                            if (sucesso && QFileInfo::exists(saida)) {
                                QMessageBox::information(
                                    this, QStringLiteral("nes2gbc"),
                                    QStringLiteral("ROM gerado:\n") + saida);
                            }
                        });
    }

    void gerar_rom_teste() {
        const QString caminho = QFileDialog::getSaveFileName(
            this, QStringLiteral("Onde salvar a ROM sintética de teste"),
            QStringLiteral("teste.nes"), QStringLiteral("ROM de NES (*.nes)"));
        if (caminho.isEmpty()) {
            return;
        }
        executar_nucleo({QStringLiteral("gerar-rom-teste"), caminho},
                        QStringLiteral("Gerando ROM sintética de teste"),
                        [this, caminho](bool sucesso) {
                            if (sucesso) {
                                definir_entrada(caminho);
                            }
                        });
    }

    void salvar_relatorio() {
        const QString caminho = QFileDialog::getSaveFileName(
            this, QStringLiteral("Salvar relatório"), QStringLiteral("relatorio.txt"),
            QStringLiteral("Texto (*.txt)"));
        if (caminho.isEmpty()) {
            return;
        }
        QFile arquivo(caminho);
        if (!arquivo.open(QIODevice::WriteOnly | QIODevice::Text)) {
            QMessageBox::warning(this, QStringLiteral("nes2gbc"),
                                 QStringLiteral("Não consegui escrever em:\n") + caminho);
            return;
        }
        arquivo.write(relatorio_->toPlainText().toUtf8());
        statusBar()->showMessage(QStringLiteral("Relatório salvo em ") + caminho);
    }
};

} // namespace

int main(int argc, char *argv[]) {
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("nes2gbc"));
    QApplication::setOrganizationName(QStringLiteral("nes2gbc"));

    JanelaPrincipal janela;
    QString captura;
    const QStringList argumentos = app.arguments();
    for (int i = 1; i + 1 < argumentos.size(); i += 2) {
        if (argumentos[i] == QStringLiteral("--entrada")) {
            janela.definir_entrada(argumentos[i + 1]);
        } else if (argumentos[i] == QStringLiteral("--saida")) {
            janela.definir_saida(argumentos[i + 1]);
        } else if (argumentos[i] == QStringLiteral("--captura")) {
            captura = argumentos[i + 1];
        }
    }
    janela.show();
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
