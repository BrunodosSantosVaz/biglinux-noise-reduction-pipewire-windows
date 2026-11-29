<div align="center">

<img src="docs/icon.svg" alt="Filtrar ruídos" width="128" height="128">

# Filtrar ruídos para Windows

**A redução de ruído do microfone do [BigLinux](https://www.biglinux.com.br) (DeepFilterNet3 e DPDFNet), agora no Windows.**

[![Windows](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/windows.yml/badge.svg?branch=develop)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/windows.yml)
[![Release](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/release.yml/badge.svg)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/actions/workflows/release.yml)
[![Última versão](https://img.shields.io/github/v/release/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows?label=vers%C3%A3o)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-1.98-CE422B?logo=rust&logoColor=white)](windows/rust-toolchain.toml)
[![C](https://img.shields.io/badge/C-SWH%20plugins-A8B9CC?logo=c&logoColor=white)](https://github.com/swh/ladspa)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?logo=windows&logoColor=white)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Instala%C3%A7%C3%A3o)
[![Licença: GPL-3.0](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-blue)](LICENSE)
[![Gitflow 100% IA](https://img.shields.io/badge/gitflow-100%25%20IA-8A2BE2)](https://github.com/users/BrunodosSantosVaz/projects/35)

<br>

[![Baixar instalador](https://img.shields.io/github/v/release/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows?style=for-the-badge&logo=windows&logoColor=white&label=Baixar%20instalador&color=2ea44f)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/releases/latest)
[![Como instalar](https://img.shields.io/badge/Como%20instalar-0078D4?style=for-the-badge&logo=bookstack&logoColor=white)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Instala%C3%A7%C3%A3o)
[![Wiki](https://img.shields.io/badge/Wiki-6E40C9?style=for-the-badge&logo=github&logoColor=white)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki)
[![Discussions](https://img.shields.io/badge/Discussions-FF6B00?style=for-the-badge&logo=github&logoColor=white)](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/discussions)
[![Quadro Kanban](https://img.shields.io/badge/Quadro%20Kanban-24292F?style=for-the-badge&logo=githubprojects&logoColor=white)](https://github.com/users/BrunodosSantosVaz/projects/35)

</div>

---

Fork de [`biglinux/biglinux-noise-reduction-pipewire`](https://github.com/biglinux/biglinux-noise-reduction-pipewire), o **Filtrar ruídos** do BigLinux. A rede neural limpa a sua voz em tempo real: ventilador, teclado, cachorro e rua somem. Discord, Meet, Teams, OBS e Zoom recebem só você.

**Sem programas de terceiros:** como o PipeWire no BigLinux, o filtro roda **direto no seu microfone**, dentro do próprio áudio do Windows (um APO). Os outros apps continuam usando o microfone de sempre. O VB-CABLE fica só como plano B, e o app avisa quando precisar dele.

## ✨ O que vem igual ao original

| Recurso | Detalhe |
|---|---|
| 🧠 **Redução de ruído** | Desligada · *Filtro leve* (DeepFilterNet3) · *Alta qualidade* (DPDFNet) · DFN3 de baixa latência |
| 🎚️ **Intensidade** | 0–100 %: quanto ruído remover |
| 🗣️ **Detecção de voz** | Silencia o que sobra quando você não fala, com 5 níveis de sensibilidade |
| 🔁 **Cancelamento de eco** | Automático / Sempre / Desligado (GTCRN-AEC); no automático, desliga sozinho com fones. *No modo cabo virtual* |
| 🎛️ **Som da voz** | Natural, Podcast ou Personalizado, com equalizador de 10 bandas (31 Hz–16 kHz) |
| 🔧 **Avançado** | Passa-altas, gate, compressor, profundidade do portão de voz, pós-filtro, silêncio inicial, mudar a voz |
| 🔊 **Áudio do sistema** | Filtra também as vozes do que você ouve |
| 📈 **Medidores e "Ouvir de volta"** | Nível de entrada e saída; escute a sua voz filtrada 2 s depois |
| 🌍 **30 idiomas** | As traduções do próprio BigLinux (português do Brasil incluído) |

E o que é só do Windows:

| Recurso | Detalhe |
|---|---|
| 🎯 **Direto no microfone** | Liga o filtro no microfone real com um clique; o app mostra se está ✔ funcionando |
| 🔌 **Plano B: cabo virtual** | Se o driver do microfone não aceitar o filtro, o app oferece o VB-CABLE, com o link para baixar |
| ℹ️ **Sobre** | Versão, desenvolvedor, links e informações do sistema com botão **Copiar**, para relatar problemas |

As configurações são gravadas no mesmo `settings.json` do original, com as mesmas regras.

## ⬇️ Instalação

1. Baixe e rode **`FiltrarRuidos-x.y.z-setup.exe`** da [última versão](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/releases/latest).
2. Abra **Filtrar ruídos** no menu Iniciar, escolha o seu microfone e clique em **🛡 Ligar no microfone**. O Windows pede permissão de administrador e o som do PC para por alguns segundos.
3. Quando aparecer **✔ Funcionando**, pronto: no Discord, Meet, OBS etc., **continue escolhendo o seu microfone de sempre**.

**Apareceu ✖ "O Windows não carregou o filtro"?** Alguns drivers de áudio não aceitam efeitos de outros programas. O próprio app oferece o plano B:

1. Instale o **[VB-CABLE](https://vb-audio.com/Cable/)** (gratuito) e reinicie o PC.
2. No app, escolha **Cabo virtual (VB-CABLE)** e, em "O microfone filtrado vai para", **`CABLE Input`**.
3. Nos outros apps, escolha **`CABLE Output`** como microfone.

Requisitos: Windows 10 ou 11, 64 bits. A IA roda na CPU, sem placa de vídeo.

> 📖 Passo a passo com imagens, dicas por aplicativo e solução de problemas: [Wiki → Instalação](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Instalação).

## 🧩 Como funciona

No Linux, o PipeWire roda uma *filter-chain* que o app do BigLinux monta. No Windows, este porte faz o papel do PipeWire e **roda exatamente a mesma cadeia**, gerada pelo mesmo código, em um destes dois caminhos:

```mermaid
flowchart LR
    subgraph APO["🎯 Direto no microfone (padrão)"]
        M1[🎙️ Microfone] --> W["Áudio do Windows (audiodg)<br/>+ APO Filtrar ruídos"]
        W --> A1[💬 Discord / Meet / OBS<br/>no próprio microfone]
    end
    subgraph CABO["🔌 Cabo virtual (plano B)"]
        M2[🎙️ Microfone<br/>WASAPI] --> R[48 kHz] --> AEC[Eco GTCRN] --> G[Cadeia do BigLinux] --> V[CABLE Input]
        V --> A2[💬 Apps em<br/>“CABLE Output”]
    end
```

O app grava as configurações também em `%ProgramData%\FiltrarRuidos`, onde o APO as lê na hora; o APO responde ali se está processando som, e é assim que o app mostra **✔ Funcionando**.

**Regra do porte:** o código original fica como está; só é reescrito em Rust o que não existe no Windows.

| Parte | Origem |
|---|---|
| Configurações, regras e montagem da cadeia (`src/`) | **Original do BigLinux**, sem mudança. Só 2 trechos `#[cfg(windows)]` para gravar arquivos |
| Motores DFN3, DFN3-LL, DPDFNet, limitador e eco | **Original** [`speech-enhancement-native`](https://github.com/biglinux/speech-enhancement-native) + 1 patch de 2 funções do sistema (`VirtualLock`, afinidade de CPU) |
| Gate, compressor, amplificador e mudança de voz | **Original** em C, [SWH plugins](https://github.com/swh/ladspa), compilado para Windows |
| Executor da *filter-chain* e filtros internos do PipeWire | **Novo em Rust** (`windows/crates/bl-chain`): fórmulas copiadas do PipeWire 1.6 |
| Filtro direto no microfone (APO) | **Novo em Rust** (`windows/crates/bl-apo`): objeto COM que o áudio do Windows carrega |
| Processador de fluxo, arquivos compartilhados, liga/desliga no registro | **Novo em Rust** (`windows/crates/bl-live`) |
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

## 🤝 Contribuir

Projeto open source: issues, ideias e PRs são bem-vindos.

- 🐞 **Bug no Windows:** abra uma [issue](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/issues/new).
- 💬 **Dúvida ou ideia:** use as [Discussions](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/discussions).
- 🔧 **Código:** leia as regras em **[CONTRIBUTING.md](CONTRIBUTING.md)**. Resumo: o código original do BigLinux não muda, o PR vai de `feature/*` para `develop` com commits no padrão Conventional Commits, e o CI precisa ficar verde num Windows real.
- 🤖 **Vai usar IA?** O [AGENTS.md](AGENTS.md) (e o [CLAUDE.md](CLAUDE.md)) tem todo o contexto: de onde o projeto veio, a arquitetura, o processo e onde paramos.

## 🙏 Créditos e licença

- **[BigLinux](https://www.biglinux.com.br)** e colaboradores: o Filtrar ruídos original, os motores nativos e as traduções.
- **DeepFilterNet** (Hendrik Schröter et al.), **DPDFNet**, **GTCRN/LocalVQE**: os modelos.
- **[SWH plugins](https://github.com/swh/ladspa)** (Steve Harris): gate, compressor e pitch.
- **PipeWire**: as fórmulas dos filtros internos.

Licença **GPL-3.0-or-later**, a mesma do original ([LICENSE](LICENSE)). Os motores nativos são MIT/Apache-2.0 e os SWH plugins GPL-2.0-or-later.

Este é um porte **não oficial**: problemas do Windows vão para as [issues deste repositório](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/issues), não para o BigLinux.

## ⭐ Star History

<a href="https://star-history.com/#BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows&type=Date" />
    <img alt="Star History" src="https://api.star-history.com/svg?repos=BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows&type=Date" />
  </picture>
</a>

O ruído sumiu? Deixe uma ⭐ no repositório.
