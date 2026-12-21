#!/usr/bin/env python3
"""Confere programaticamente os textos da GUI nos três idiomas.

Cada campo de struct TextosGui precisa ser atribuído em
textos_portugues(), textos_ingles() e textos_espanhol(); campo
esquecido fica nullptr e quebra a janela naquele idioma.
"""
import pathlib, re, sys
fonte = pathlib.Path(__file__).resolve().parent.parent / "interface-qt/src/main.cpp"
texto = fonte.read_text(encoding="utf-8")
struct = re.search(r"struct TextosGui \{(.*?)\n\};", texto, re.S).group(1)
campos = re.findall(r"const char \*(\w+) =", struct)
falhas = []
for funcao in ["textos_portugues", "textos_ingles", "textos_espanhol"]:
    inicio = texto.index(f"TextosGui {funcao}()")
    fim = texto.index("\n    return t;", inicio)
    corpo = texto[inicio:fim]
    atribuidos = set(re.findall(r"t\.(\w+) =", corpo))
    faltando = [c for c in campos if c not in atribuidos]
    if faltando:
        falhas.append(f"{funcao}: faltam {', '.join(faltando)}")
    print(f"{funcao}: {len(atribuidos)}/{len(campos)} campos")
if falhas:
    print("\n".join(falhas), file=sys.stderr)
    raise SystemExit(1)
print("textos da GUI conferidos: pt/en/es completos")
