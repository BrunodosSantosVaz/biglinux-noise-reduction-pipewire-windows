# AGENTS.md: instruções para IAs

Este arquivo é para **qualquer IA** (Claude Code, Copilot, Codex, Cursor, Gemini…) que for dar manutenção neste repositório. Leia inteiro antes de mexer em qualquer coisa. Humanos: comecem pelo [README](README.md) e pelo [CONTRIBUTING](CONTRIBUTING.md).

## 1. O que é

**Filtrar ruídos para Windows**: porte não oficial do [Filtrar ruídos](https://github.com/biglinux/biglinux-noise-reduction-pipewire) do BigLinux, o app de redução de ruído do microfone do BigLinux (`biglinux-noise-reduction-pipewire`). Ele usa DeepFilterNet3, DPDFNet e cancelamento de eco GTCRN.

- **Para que serve:** limpar a voz do microfone em tempo real no Windows. O caminho padrão é um **APO** (Audio Processing Object): o próprio áudio do Windows roda o filtro no microfone real, e Discord, Meet, OBS etc. continuam usando o microfone de sempre, como no BigLinux com o PipeWire. O plano B, que o app oferece quando o driver não aceita o APO, é um cabo virtual (VB-CABLE): o app filtra e toca em `CABLE Input`, e os apps usam `CABLE Output`.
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
    bl-core/                 ← inclui src/ original via #[path] (nada copiado); level.rs = o driver Windows do controlador de volume original (`src/agc/{features,control}.rs`, intactos): `Follower` (Acompanhar minha voz) e `Pass` (Ajustar volume)
    bl-chain/                ← executor Rust da filter-chain do PipeWire + filtros internos (fórmulas do PipeWire 1.6) + carregador LADSPA
    bl-aec/                  ← cancelador de eco GTCRN-AEC
    bl-live/                 ← compartilhado app↔APO: regra da cadeia (mic_spec), Processor (48 kHz ↔ qualquer taxa/canais),
                               agc.rs = a parte digital do volume do microfone (ganho em dB depois do filtro), echoref.rs = fila da referência de eco (alto-falantes → microfone, dentro do audiodg),
                               extras.json em ProgramData = ganho digital + eco, lidos pelo APO,
                               arquivos em %ProgramData%\FiltrarRuidos (settings.json, status-<endpoint>.json),
                               fx.rs = liga/desliga o APO no registro do endpoint (com backup), reg.rs = registro Win32
    bl-apo/                  ← a DLL do APO (filtrar_ruidos_apo.dll): COM à mão (com agregação), runtime.rs = grafo na thread de áudio
    fftw-shim/               ← substitui a FFTW para o pitch_scale do SWH
    bl-app/                  ← app: WASAPI (cpal), janela (egui), apo.rs (estado do APO + passos de administrador), sysinfo.rs, tray.rs (ícone na bandeja; fechar a janela esconde) → filtrar-ruidos.exe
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

**Fluxo do áudio, modo APO (padrão):** o `audiodg.exe` carrega `filtrar_ruidos_apo.dll` como efeito de fluxo (SFX) do microfone → `Processor` (mono, reamostragem para 48 kHz se preciso, atraso fixo de 25 ms) → **mesma cadeia do original** (`mic_spec`) → de volta ao microfone. Eco: um segundo APO, de *endpoint* (EFX), nos alto-falantes passa o som adiante sem mexer e copia o mix para `echoref`; o APO do microfone puxa essa referência e roda o GTCRN-AEC antes da cadeia. Os dois vivem no mesmo `audiodg.exe`; se não, não há referência e o microfone passa sem cancelar (o app mostra "esperando som dos alto-falantes"). O app abre o microfone só para os medidores e o "Ouvir de volta".

**Fluxo do áudio, modo cabo virtual:** microfone (WASAPI) → reamostragem 48 kHz → AEC (referência = loopback dos alto-falantes) → **mesma cadeia do original** (`build_mic_conf`), executada por `bl-chain` em blocos de 480 amostras → `CABLE Input`.

### O APO em detalhe

- **CLSID** `{5D482C31-FCDD-426F-80AD-2496ABD91BE3}` (igual em `bl_live::fx::CLSID` e `bl_apo::com`, há teste). Registro: `DllRegisterServer` grava `HKLM\SOFTWARE\Classes\CLSID\{clsid}` e `...\AudioEngine\AudioProcessingObjects\{clsid}`. O instalador chama `filtrar-ruidos.exe --apo-register`.
- **Ligar no microfone:** `HKLM\...\MMDevices\Audio\Capture\{endpoint}\FxProperties` recebe o SFX `{d04e05a6-…},5` = nosso CLSID, a lista composta `…,13` = [efeitos do driver…, nosso] e os modos `{d3993a3f-…},5` com DEFAULT; "Desativar aprimoramentos" (`{1da5d803-…},5` em `Properties`) volta para 0. Os administradores não têm escrita nessas chaves: `reg::Key::create` usa `REG_OPTION_BACKUP_RESTORE` com SeRestorePrivilege, sem mexer na ACL. O backup fica em `%ProgramData%\FiltrarRuidos\backup-{endpoint}.json`, e desligar restaura exatamente o que havia.
- **Passos de administrador:** o app roda a si mesmo elevado (`runas`) com `--apo-enable <id>`, `--apo-disable <id>`, `--apo-restart-audio`, `--apo-disable-all` (desinstalador), `--apo-register` e `--apo-unregister`. Erros vão para `%ProgramData%\FiltrarRuidos\last-error.txt`.
- **Configurações e status:** o app grava `settings.json` (as `apo_settings`) em ProgramData; o watcher do APO relê a cada 250 ms e troca controles ou o grafo sem travar a thread de áudio (rtrb + "lixeira" liberada fora dela). O APO grava `status-<endpoint>.json` a cada 500 ms; o app mostra **✔ Funcionando** quando `last_audio_ms` tem menos de 3 s.
- **Segurança da thread de áudio:** `catch_unwind` em volta de tudo; se algo entrar em pânico, o APO passa o microfone sem filtrar (nunca derruba o áudio do Windows). Nenhuma alocação ou liberação de grafo na thread de áudio.
- **Limitações conhecidas:** o eco no modo APO nunca foi testado num Windows real (as chaves `EFX` `…,7`/`,15`/modos `,7` e o alinhamento sem estimar atraso são o ponto a confirmar); apps que abrem o microfone em modo *raw* pulam os efeitos; alguns drivers não aceitam SFX de terceiros. Por isso o app oferece o VB-CABLE quando não vê o status.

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

Os testes de verdade rodam **num Windows real** no CI (`windows.yml`, job `Test (Windows)`): os grafos com DFN3, DFN3-LL, DPDFNet e eco; o APO carregado como o Windows carrega (`bl-apo/tests/apo_com.rs`: agregação COM, formatos, LockForProcess, APOProcess a 44,1 kHz e 48 kHz, configuração ao vivo e status); o liga/desliga no registro (HKCU nos testes, e o HKLM real com privilégio depois da instalação); e a instalação e desinstalação silenciosas. O runner não tem microfone: **que o Windows carregue o APO num microfone de verdade só se confirma num PC real.** **O Wine não basta:** ele escondeu a falta dos pesos do DPDFNet porque enxergava o `/usr/share` do Linux.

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
- **v0.2.0** (épico #8): APO direto no microfone (padrão), VB-CABLE como plano B oferecido pelo app, cartão de status (verde, amarelo ou vermelho) e tela **Sobre** (desenvolvedor, links, informações do sistema com Copiar).
- Repositório limpo: só o que o Windows usa ficou no fork (528 arquivos Linux-only removidos).
- Wiki com 8 páginas, quadro em Kanban, Discussions ativado.
- **Pendente (só o dono pode fazer):** testar num PC Windows de verdade: (1) "Ligar no microfone" mostra ✔ Funcionando e o Discord recebe a voz limpa; (2) se mostrar ✖, o plano B com VB-CABLE.
- **Ideias de próximo passo, sem pedido do dono:** ícone `.ico` no app e no instalador (`windows/installer/icon.ico`; o `build.rs` já o usa se existir); cancelamento de eco no modo APO (o Windows 11 oferece referência de loopback a APOs de AEC); assinatura de código do instalador e da DLL.

- **Paridade de layout com o original** (branch `feature/linux-parity-ui`): **uma única tela, sem menu lateral** (coluna central), com os mesmos grupos de linhas, na ordem: Redução de ruído com **método de IA** explícito: DFN3 / DPDFNet / DFN3-LL; Ruídos que ainda passam; **Microfone** (estado do filtro, medidor, ouvir retorno); Eco; Microfone em uso; Som da voz; Volume do microfone com *Acompanhar minha voz* e faixa mínimo–máximo) (o painel ao vivo é o grupo *Microfone*). Ícone no `.exe`, na janela e na bandeja (`installer/icon.ico` e `bl-app/assets/icon-64.rgba` saem de `docs/icon.svg`); o instalador liga o início com o Windows (`--tray`).
- **Diferença conhecida do original:** o volume automático é **digital** (o APO não controla o volume do hardware do Windows); o do original move o volume do PipeWire.
- **Volume do microfone igual ao original:** botão 0–300%, *Acompanhar minha voz* com mínimo/máximo, *Aplicar limites* e *Ajustar volume* (a calibração do original, 8 s). O controlador é o do original; no Windows o atuador (`bl-app/src/level.rs`) é o volume de captura do Windows (`IAudioEndpointVolume`, em dB, na faixa do hardware) mais um ganho digital depois do filtro para o que o hardware não alcança (a escala é a do wpctl: 100% = 0 dB, 300% = +28,6 dB). Calibrações ficam em `mic_calibration` do `settings.json`, por endpoint. Testado num Windows real (microfone Plantronics: hardware de só −2..+2 dB).
- **Eco no modo APO** (APO nos alto-falantes + referência em memória) implementado, **ainda sem teste em Windows real**.
- **Ainda sem:** a página de diagnóstico.

## 7. Trazer novidades do original

```bash
git fetch upstream
git diff 36352f3 upstream/main -- src po    # o que mudou no que usamos
```

Traga só `src/` (os arquivos que existem aqui) e `po/`. Recompile, rode os testes, ajuste o `bl-chain` se o original passar a usar um filtro interno novo do PipeWire, e atualize o commit-base citado na seção 1.

- **Bandeja (v0.4.0):** a janela escondida não recebe quadros do egui, então o clique no ícone mostra a janela com Win32 (`FindWindowW` + `ShowWindow` + `SetForegroundWindow`) antes de avisar o egui; `--tray` esconde a janela no primeiro quadro (o eframe ignora `with_visible(false)`). Testado no Windows real postando a mensagem do ícone (`tray_icon_app`, 6002, `WM_LBUTTONUP`/`DBLCLK`).
- **APO dos alto-falantes:** o Windows para um efeito ocioso (nada tocando), então o estado «funcionando» vale enquanto o `audiodg` que escreveu o status estiver vivo (`pid_alive`), não só com áudio nos últimos 3 s. Testado: o EFX registra, carrega e passa quadros quando algo toca.
- **Ajustar volume com limites:** o resultado de uma calibração com limites desenhados estica os limites (`add_place`, o passe «position» do original); sem limites, começa o volume do dia a dia (`start_round`). O ganho digital que muda a cada passo da calibração só envia `Engine::set_gain` e grava `extras.json` (sem reconciliar o motor).
