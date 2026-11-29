# Como contribuir

Obrigado por querer ajudar! Este é um projeto open source (GPL-3.0-or-later) mantido com IA, mas **contribuições humanas são bem-vindas**.

## Antes de começar

- **Problema só do Windows?** Abra uma [issue aqui](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/issues). Problemas que também acontecem no Linux vão para o [BigLinux](https://github.com/biglinux/biglinux-noise-reduction-pipewire/issues).
- **Dúvida ou ideia?** Use as [Discussions](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/discussions).
- **Mudança grande?** Abra uma issue antes para combinar o caminho.

## Regras

1. **O código original fica como está.** `src/`, `po/` e os submódulos em `windows/vendor/` são do BigLinux e do SWH. Só entra um bloco `#[cfg(windows)]` quando for indispensável. Mudanças nos motores vão como patch em `windows/patches/`. Correções que valem também para o Linux devem ir primeiro para o projeto original.
2. **Mesmos recursos e parâmetros do original:** mesmos nomes, faixas e padrões.
3. **Gitflow:** crie `feature/<nome>` (ou `bugfix/<nome>`) a partir de `develop` e abra o PR para `develop`. Só os mantenedores abrem `release/*` e `hotfix/*`.
4. **Commits em inglês**, no padrão [Conventional Commits](https://www.conventionalcommits.org/): `feat: …`, `fix: …`, `docs: …`.
5. **CI verde é obrigatório:** o PR compila tudo e roda os testes num Windows real. Adicione testes para o que mudar.
6. **Documentação:** se mudou o comportamento, atualize o README ou a [Wiki](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki).
7. **Traduções:** vêm do BigLinux (`po/*.po`). Traduza lá; os textos novos só do Windows ficam em `windows/crates/bl-app/src/i18n.rs`.
8. **Licença:** ao contribuir, você concorda que o seu código é distribuído sob a GPL-3.0-or-later.
9. **Respeito:** trate todos com educação. Ataques pessoais e assédio não são tolerados.

## Ambiente

Veja [Wiki → Compilar e testar](https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows/wiki/Compilar-e-testar). Resumo:

```bash
git clone --recursive https://github.com/BrunodosSantosVaz/biglinux-noise-reduction-pipewire-windows.git
cd biglinux-noise-reduction-pipewire-windows/windows
./tools/build-windows.sh && ./tools/package-windows.sh
cargo test --workspace
```

Vai usar IA para contribuir? Aponte-a para o [AGENTS.md](AGENTS.md): lá está todo o contexto do projeto.
