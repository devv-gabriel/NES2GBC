# rede_neural — relatório

Crate novo e isolado (nenhum arquivo existente foi tocado). MLP pequena
(10 → 24 → 12 → 1, tanh nas ocultas, saída linear) com retropropagação
e Adam, escrita do zero, zero dependências, determinística: LCG próprio
com semente fixa para inicialização e embaralhamento — mesma semente +
mesmos dados = mesma previsão bit a bit (há teste disso).

**Regra dura implementada no tipo, não em convenção:** a rede só produz
`Proposta` (candidato + ganho previsto, ordenada). Quem decide é
`passar_pela_porta(propostas, verificador)`, onde o verificador é uma
closure do chamador que deve rodar a prova determinística (diferencial,
testes, equivalência). Só ela constrói `PropostaAprovada` — campos
privados, sem construtor público, sem `Default`, sem `From<Proposta>`.
Rejeitada é descartada e registrada em `RegistroRejeicao` com o motivo
devolvido pelo verificador. O integrador deve aceitar apenas
`PropostaAprovada` para alterar a ROM; assim não há caminho público
para a rede aprovar a própria proposta.

Aplicação: ranquear candidatos de otimização da IR
(`EquivalenciaNativa`, `Fusao`, `OrdenacaoApresentacao`) a partir de
`Caracteristicas` (tamanho, efeitos colaterais, acessos dinâmicos,
custo estimado em ciclos/execução, frequência no trace em
execuções/quadro, registradores vivos, ramificações). Treino a partir
de `ExemploRotulado` com ganho **medido**; `propor_ordenado` devolve a
ordem de tentativa. Nada da rede vai para a ROM: ela só ordena o que
será provado em tempo de compilação no PC.

## Números medidos (benchmark sintético)

Conjunto sintético com função de ganho conhecida e interações não
lineares (barreira de efeitos/acessos, maturidade do tamanho, pressão
de registradores, ramificações, por tipo), **fator oculto** multiplicativo
0,55–1,45 que as características não capturam e ruído determinístico
(desvio ≈ 12% do ganho + 10 ciclos). 5 pares treino/teste disjuntos
(2.000 treino / 500 teste, sementes distintas), métrica = ganho total
dos top-k escolhidos ÷ ganho dos top-k do oráculo (1,0 = perfeito).
Reproduzir: `cargo run --release --manifest-path crates/rede_neural/Cargo.toml --example benchmark`

| top-k | rede | heurística custo | heurística custo×freq |
|------:|-----:|-----------------:|----------------------:|
| 10    | **0,8867** | 0,2750 | 0,5787 |
| 20    | **0,9250** | 0,2771 | 0,7200 |
| 50    | **0,9516** | 0,4180 | 0,7940 |

Por par, top-20 da rede variou de 0,8941 a 0,9547 (nunca abaixo das
heurísticas). EQM de treino caiu de ~4,0–5,0×10⁷ para ~1,6–4,3×10⁶.

Tempo (release, nesta máquina compartilhada; variou entre execuções):
treino de 2.000 exemplos × 90 épocas ≈ **0,8–1,6 s**; inferência
ordenando 500 candidatos ≈ **0,9–2,2 ms** (~2–4 µs/candidato).
Suíte: `cargo test --manifest-path crates/rede_neural/Cargo.toml` —
4/4 testes em ~1,3 s (o `Cargo.toml` do crate traz `[profile.test]
opt-level = 2` enquanto isolado; sem ele o teste de benchmark em debug
leva ~10 s).

## Limites honestos

- **O benchmark é sintético.** A rede ganhou das heurísticas porque a
  função de ganho tem interações que um fator só (custo, ou
  custo×frequência) não captura. Na IR real, o ganho medido pode ser
  mais ruidoso, as características podem não bastar e a vantagem pode
  ser menor — ou nenhuma. Só exemplos rotulados reais (aplicar a
  otimização, medir ciclos, rodar o diferencial) respondem isso.
- Com poucos exemplos reais (dezenas), a rede provavelmente perde para
  a heurística custo×frequência; ela só se paga com centenas/milhares
  de medições acumuladas entre ROMs. Até lá, usar a heurística como
  ordem e a rede como experimento registrado, sem efeito na ROM.
- A rede **não prova nada** e não aumenta a precisão da conversão por
  si: ela só decide a ordem de tentativa. Precisão continua vindo do
  diferencial/testes na porta. Se o verificador for fraco, a porta é
  fraca — a garantia é "nada entra sem o verificador aprovar", não
  "o verificador está certo".
- Sem persistência de pesos ainda (treina do zero a cada uso, ~1 s).
  Salvar/carregar pesos é trabalho futuro se o treino crescer.
- Distribuição fora do treino (mapper novo, padrão muito diferente)
  pode gerar previsão ruim; a porta contém o estrago (rejeita), mas o
  tempo de prova pode ser gasto em candidatos ruins. Registrar
  rejeições e realimentar o treino com o ganho medido real.

## Como integrar

1. Adicionar `"crates/rede_neural"` aos `members` do `Cargo.toml` da
   raiz; no `Cargo.toml` deste crate, trocar version/edition/license
   por `*.workspace = true` e **remover** as tabelas `[workspace]` e
   `[profile.test]` (só existem para ele compilar isolado).
2. Coletar características dos candidatos da IR e frequência do trace
   do oráculo; montar `Candidato { id, tipo, caracteristicas }`.
3. Rotular exemplos aplicando cada otimização de forma isolada e
   medindo o ganho (ciclos/quadro) — nunca com a previsão da rede.
4. `RedeNeural::treinar(&exemplos, &ConfigTreino::default())` →
   `rede.propor_ordenado(&candidatos)` →
   `passar_pela_porta(&propostas, |p| provar(p))`, onde `provar` roda o
   diferencial/testes e devolve `Err(motivo)` em qualquer divergência.
5. Aplicar na ROM somente `resultado.aprovadas`; guardar
   `resultado.rejeitadas` no relatório da conversão.
