# AGENTS.md: instruções para IAs

Este arquivo é para **qualquer IA** (Claude Code, Copilot, Codex, Cursor, Gemini…) que for dar manutenção neste repositório. Leia inteiro antes de mexer em qualquer coisa. Humanos: comecem pelo [README](README.md) e pelo [CONTRIBUTING](CONTRIBUTING.md).

## 1. O que é

**Filtrar ruídos para Windows**: porte não oficial do [Filtrar ruídos](https://github.com/biglinux/biglinux-noise-reduction-pipewire) do BigLinux, o app de redução de ruído do microfone do BigLinux (`biglinux-noise-reduction-pipewire`). Ele usa DeepFilterNet3, DPDFNet e cancelamento de eco GTCRN.

- **Para que serve:** limpar a voz do microfone em tempo real no Windows. A voz filtrada vai para um cabo de áudio virtual (VB-CABLE); Discord, Meet, OBS etc. usam `CABLE Output` como microfone.
- **De onde veio:** fork de `biglinux/biglinux-noise-reduction-pipewire`, a partir do commit `36352f3` (2026-11-01, "Merge dev-talesam into main"). O remoto `upstream` aponta para o original.
- **Dono:** Bruno dos Santos Vaz (`BrunodosSantosVaz`). Repositório público: `BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows`.
- **Licença:** GPL-3.0-or-later, a mesma do original. Os motores nativos são MIT/Apache-2.0 e os SWH plugins GPL-2.0-or-later.

## 2. Regra de ouro do porte

> **O código original fica como está. Só é reescrito em Rust o que não existe no Windows.**

- `src/` é o **código original do BigLinux** (configurações, regras e montagem da *filter-chain*). Não refatore, não reformate e não "melhore". A única mudança permitida é um bloco `#[cfg(windows)]` quando o original usa algo que só existe no Unix. Hoje existe **só um**: `atomic_write_private` em `src/config.rs`.
- Os motores (`windows/vendor/speech-enhancement-native`, submódulo do original) **não são editados no submódulo**. A diferença para o Windows fica em `windows/patches/speech-enhancement-native/0001-windows.patch` (`VirtualLock` e afinidade de CPU), aplicada por `windows/tools/apply-patches.sh`. É exclusiva do Windows: o Linux não muda.
- Os SWH plugins (`windows/vendor/swh-plugins`, submódulo `swh/ladspa` v0.4.17) são o C original, compilado com MinGW.
- **Mesmos recursos e parâmetros do original.** Se o original tem um ajuste, o Windows tem o mesmo, com o mesmo nome, faixa e padrão.

## 3. Arquitetura

```
src/                         ← ORIGINAL BigLinux (config, gain_policy, pipeline/*)
po/*.po                      ← traduções originais (30 idiomas), embutidas no app
windows/
  Cargo.toml                 ← workspace (exclude = ["vendor"]); versão em windows/VERSION
  rust-toolchain.toml        ← Rust 1.98.1 (1.98.0 compila errado vtables do realfft)
  crates/
    bl-core/                 ← inclui src/ original via #[path] (nada copiado)
    bl-chain/                ← executor Rust da filter-chain do PipeWire + filtros internos (fórmulas do PipeWire 1.6) + carregador LADSPA
    bl-aec/                  ← cancelador de eco GTCRN-AEC
    fftw-shim/               ← substitui a FFTW para o pitch_scale do SWH
    bl-app/                  ← app: WASAPI (cpal), reamostragem (rubato), janela (egui) → filtrar-ruidos.exe
  native/swh/                ← config.h para compilar os SWH no Windows
  patches/                   ← patches aplicados aos submódulos
  tools/
    apply-patches.sh
    build-windows.sh         ← motores + plugins → dist/ladspa, dist/models
    package-windows.sh       ← app + instalador NSIS → dist/FiltrarRuidos-<versão>-setup.exe
  installer/filtrar-ruidos.nsi
.github/workflows/
  windows.yml                ← build (Linux→Windows) + testes em windows-latest
  release.yml                ← push em main → tag vX.Y.Z + Release + back-merge em develop
docs/icon.svg                ← ícone original do app
```

**Fluxo do áudio:** microfone (WASAPI) → reamostragem 48 kHz → AEC (referência = loopback dos alto-falantes) → **mesma cadeia do original** (`build_mic_conf`), executada por `bl-chain` em blocos de 480 amostras → `CABLE Input`.

**Recursos em tempo de execução** (o app procura ao lado do `.exe`, e as variáveis sobrescrevem):

| O quê | Pasta padrão | Variável |
|---|---|---|
| Plugins LADSPA (`*.dll`) | `ladspa\` | `BL_LADSPA_DIR` |
| Modelo de eco (`.gguf`) | `models\` | `AEC_GTCRN_GGUF` |
| Pesos do DPDFNet | `models\dpdfnet2_48khz_hr-w8a16\` | `DPDFNET_NATIVE_MODEL` |

Configurações: o mesmo `settings.json` do original, mais `windows-devices.json` (dispositivos escolhidos) na pasta de configuração do usuário.

## 4. Compilar e testar

Tudo compila no **Linux** (cross-compile `x86_64-pc-windows-gnu`):

```bash
git submodule update --init --recursive
cd windows
./tools/build-windows.sh
./tools/package-windows.sh
cargo test --workspace          # testes no Linux (precisa libasound2-dev, libglib2.0-dev)
```

Os testes de verdade rodam **num Windows real** no CI (`windows.yml`, job `Test (Windows)`): 17 testes, com DFN3, DFN3-LL, DPDFNet e eco, mais instalação e desinstalação silenciosas do instalador. **O Wine não basta:** ele escondeu a falta dos pesos do DPDFNet porque enxergava o `/usr/share` do Linux.

Armadilhas conhecidas:

- No shell do dono, `cp` e `ls` têm alias interativo. Em scripts use `command cp -f` e `command ls`.
- Os streams do cpal não são `Send`. Eles ficam na thread principal (`Path` em `engine.rs`); o worker só vê os rings `rtrb`.
- O submódulo `speech-enhancement-native` aparece como modificado depois do `apply-patches.sh`. **Nunca** faça commit dele.
- O `gh` deste clone tem dois remotos. Sempre passe `--repo BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows`, senão o PR vai para o BigLinux.

## 5. Processo: gitflow 100% IA

Inspirado no [Big Bang](https://github.com/BrunodosSantosVaz/big-bang), **sem travas manuais**: a IA planeja, codifica, abre o PR e **mescla sozinha quando o CI fica verde**.

- `feature/*` ou `bugfix/*` → PR para `develop`.
- `release/x.y.z` (sai de `develop`, sobe `windows/VERSION` e `windows/Cargo.toml`) → PR para `main`.
- `hotfix/*` → PR para `main`. Se for só documentação, não mude a versão: o `release.yml` vê que a tag existe e não publica.
- Push em `main` faz o `release.yml` criar a tag `vX.Y.Z` e a Release (`FiltrarRuidos-X.Y.Z-setup.exe` + `SHA256SUMS.txt`), e depois fazer o back-merge em `develop`.
- **Merge commit** sempre: nunca squash, nunca `--force`.
- Commits em inglês, no padrão [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `ci:`, `chore:`…).
- Quadro Kanban: [Projeto #35](https://github.com/users/BrunodosSantosVaz/projects/35), com Status Backlog → Todo → Coding → In Review → Done → Released (ou Cancelled) e os campos Tipo, Prioridade e Versão. Coloque cada issue ou PR no quadro (`gh project item-add 35 --owner "@me" --url <url>`) e mova o Status conforme anda.
- Documentação: o README é a vitrine; o detalhe vai na [Wiki](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki) (repo `.wiki.git`). Mudou o comportamento? Atualize os dois.
- Idioma: README, Wiki, issues e conversa com o dono em **português do Brasil**; código, comentários e commits em **inglês**.

## 6. Onde paramos (atualize ao terminar cada entrega)

- **v0.1.0 publicada** (2026-11-29): instalador NSIS na Release. CI verde num Windows real.
- Repositório limpo: só o que o Windows usa ficou no fork (528 arquivos Linux-only removidos).
- Wiki com 8 páginas, quadro em Kanban, Discussions ativado.
- **Pendente (só o dono pode fazer):** teste de uso real num PC Windows com VB-CABLE (épico #1, em *In Review*).
- **Ideias de próximo passo, sem pedido do dono:** ícone `.ico` no app e no instalador (`windows/installer/icon.ico`; o `build.rs` já o usa se existir); deixar de depender do VB-CABLE com um APO (Audio Processing Object) aplicado ao microfone real ou um driver próprio assinado.

## 7. Trazer novidades do original

```bash
git fetch upstream
git diff 36352f3 upstream/main -- src po    # o que mudou no que usamos
```

Traga só `src/` (os arquivos que existem aqui) e `po/`. Recompile, rode os testes, ajuste o `bl-chain` se o original passar a usar um filtro interno novo do PipeWire, e atualize o commit-base citado na seção 1.
