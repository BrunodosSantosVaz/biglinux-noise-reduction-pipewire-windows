<div align="center">

<img src="docs/icon.svg" alt="Filtrar ruídos" width="128" height="128">

# Filtrar ruídos para Windows

**A redução de ruído do microfone do [BigLinux](https://www.biglinux.com.br) (DeepFilterNet3 e DPDFNet), agora no Windows.**

[![Windows](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/windows.yml/badge.svg?branch=develop)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/windows.yml)
[![Release](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/release.yml/badge.svg)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/release.yml)
[![Última versão](https://img.shields.io/github/v/release/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows?label=vers%C3%A3o)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/releases/latest)
[![Licença: GPL-3.0](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-blue)](LICENSE)
[![Gitflow 100% IA](https://img.shields.io/badge/gitflow-100%25%20IA-8A2BE2)](https://github.com/users/BrunodosSantosVaz/projects/35)

[⬇️ Baixar](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/releases/latest) ·
[📖 Wiki](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki) ·
[🗂️ Quadro](https://github.com/users/BrunodosSantosVaz/projects/35) ·
[🐞 Reportar problema](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/issues/new)

</div>

---

Fork de [`biglinux/biglinux-noise-reduction-pipewire`](https://github.com/biglinux/biglinux-noise-reduction-pipewire), o **Filtrar ruídos** do BigLinux. A rede neural limpa a sua voz em tempo real: ventilador, teclado, cachorro e rua somem. Discord, Meet, Teams, OBS e Zoom recebem só você.

## ✨ O que vem igual ao original

| Recurso | Detalhe |
|---|---|
| 🧠 **Redução de ruído** | Desligada · *Filtro leve* (DeepFilterNet3) · *Alta qualidade* (DPDFNet) · DFN3 de baixa latência |
| 🎚️ **Intensidade** | 0–100 %: quanto ruído remover |
| 🗣️ **Detecção de voz** | Silencia o que sobra quando você não fala, com 5 níveis de sensibilidade |
| 🔁 **Cancelamento de eco** | Automático / Sempre / Desligado (GTCRN-AEC); no automático, desliga sozinho com fones |
| 🎛️ **Som da voz** | Natural, Podcast ou Personalizado, com equalizador de 10 bandas (31 Hz–16 kHz) |
| 🔧 **Avançado** | Passa-altas, gate, compressor, profundidade do portão de voz, pós-filtro, silêncio inicial, mudar a voz |
| 🔊 **Áudio do sistema** | Filtra também as vozes do que você ouve |
| 📈 **Medidores e "Ouvir de volta"** | Nível de entrada e saída; escute a sua voz filtrada 2 s depois |
| 🌍 **30 idiomas** | As traduções do próprio BigLinux (português do Brasil incluído) |

As configurações são gravadas no mesmo `settings.json` do original, com as mesmas regras.

## ⬇️ Instalação

1. Instale o **[VB-CABLE](https://vb-audio.com/Cable/)** (gratuito). Ele cria o "microfone virtual" por onde a sua voz filtrada sai.
2. Baixe e rode **`FiltrarRuidos-x.y.z-setup.exe`** da [última versão](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/releases/latest).
3. Abra **Filtrar ruídos** no menu Iniciar e escolha:
   - **Microfone real:** o seu microfone;
   - **O microfone filtrado vai para:** `CABLE Input`.
4. No Discord, Meet, OBS etc., escolha **`CABLE Output`** como microfone.

Requisitos: Windows 10 ou 11, 64 bits. A IA roda na CPU, sem placa de vídeo.

> 📖 Passo a passo com imagens, dicas por aplicativo e solução de problemas: [Wiki → Instalação](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Instalação).

## 🧩 Como funciona

No Linux, o PipeWire roda uma *filter-chain* que o app do BigLinux monta. No Windows, este porte faz o papel do PipeWire e **roda exatamente a mesma cadeia**, gerada pelo mesmo código:

```mermaid
flowchart LR
    M[🎙️ Microfone<br/>WASAPI] --> R[Reamostragem<br/>48 kHz]
    S[🔊 Alto-falantes<br/>loopback] -.referência.-> AEC
    R --> AEC[Cancelador de eco<br/>GTCRN]
    AEC --> G["Cadeia original do BigLinux<br/>(passa-altas → DFN3/DPDFNet → gate → compressor → EQ…)"]
    G --> V[CABLE Input]
    V --> A[💬 Discord / Meet / OBS<br/>“CABLE Output”]
```

**Regra do porte:** o código original fica como está; só é reescrito em Rust o que não existe no Windows.

| Parte | Origem |
|---|---|
| Configurações, regras e montagem da cadeia (`src/`) | **Original do BigLinux**, sem mudança. Só 2 trechos `#[cfg(windows)]` para gravar arquivos |
| Motores DFN3, DFN3-LL, DPDFNet, limitador e eco | **Original** [`speech-enhancement-native`](https://github.com/biglinux/speech-enhancement-native) + 1 patch de 2 funções do sistema (`VirtualLock`, afinidade de CPU) |
| Gate, compressor, amplificador e mudança de voz | **Original** em C, [SWH plugins](https://github.com/swh/ladspa), compilado para Windows |
| Executor da *filter-chain* e filtros internos do PipeWire | **Novo em Rust** (`windows/crates/bl-chain`): fórmulas copiadas do PipeWire 1.6 |
| Captura e saída de áudio, janela | **Novo em Rust** (`windows/crates/bl-app`): WASAPI (cpal) e egui |

Detalhes em [Wiki → Arquitetura](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Arquitetura).

## 🛠️ Compilar

Compila a partir do Linux (cross-compile com MinGW), como o CI faz:

```bash
git clone --recursive https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows.git
cd biglinux-noise-reduction-pipewire-windows/windows
rustup target add x86_64-pc-windows-gnu      # Rust 1.98.1 (rust-toolchain.toml)
# Arch/Manjaro: mingw-w64-gcc perl-xml-parser nsis · Debian/Ubuntu: gcc-mingw-w64-x86-64 libxml-parser-perl nsis
./tools/build-windows.sh       # motores + plugins → dist/ladspa, dist/models
./tools/package-windows.sh     # app + instalador → dist/FiltrarRuidos-<versão>-setup.exe
```

Testes, inclusive no Wine: [Wiki → Compilar e testar](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Compilar-e-testar).

## 🔄 Processo: gitflow 100% IA

Inspirado no [Big Bang](https://github.com/BrunodosSantosVaz/big-bang), **sem travas manuais**: a IA planeja, codifica, abre o PR e mescla quando o CI fica verde.

```mermaid
flowchart LR
    F[feature/*] -->|PR + CI verde| D[develop]
    D --> RL[release/x.y.z] -->|PR + CI verde| MA[main]
    MA -->|Actions| T[tag vX.Y.Z + Release<br/>com instalador]
    MA -.back-merge automático.-> D
    H[hotfix/*] -->|PR + CI verde| MA
```

- Cada branch e PR compila os motores, o app e o instalador, e roda **todos os testes num Windows de verdade** (GitHub Actions `windows-latest`), inclusive instalar e desinstalar em modo silencioso.
- Merge em `main` publica a Release com o instalador e o `SHA256SUMS.txt`.
- O andamento fica no [quadro do Projeto](https://github.com/users/BrunodosSantosVaz/projects/35): Backlog → Todo → Coding → In Review → Done → Released.

Regras completas: [Wiki → Processo](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Processo).

## 🙏 Créditos e licença

- **[BigLinux](https://www.biglinux.com.br)** e colaboradores: o Filtrar ruídos original, os motores nativos e as traduções.
- **DeepFilterNet** (Hendrik Schröter et al.), **DPDFNet**, **GTCRN/LocalVQE**: os modelos.
- **[SWH plugins](https://github.com/swh/ladspa)** (Steve Harris): gate, compressor e pitch.
- **PipeWire**: as fórmulas dos filtros internos.

Licença **GPL-3.0-or-later**, a mesma do original ([LICENSE](LICENSE)). Os motores nativos são MIT/Apache-2.0 e os SWH plugins GPL-2.0-or-later.

Este é um porte **não oficial**: problemas do Windows vão para as [issues deste repositório](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/issues), não para o BigLinux.
