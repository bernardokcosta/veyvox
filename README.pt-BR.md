[English](README.md) · [Português (Brasil)](README.pt-BR.md)

<div align="center">
<img src="assets/brand/app-icon-1024.png" alt="Veyvox" width="144" />

# Veyvox

**Comunicação para sua comunidade, na infraestrutura que você controla.**

Chat · voz · vídeo · compartilhamento de tela · minijogos

[Downloads](https://github.com/bernardokcosta/veyvox/releases) · [Documentação](docs/systems/) · [Problemas](https://github.com/bernardokcosta/veyvox/issues) · [Segurança](SECURITY.md)

</div>

Veyvox é uma plataforma de comunicação auto-hospedada e mantida de forma
independente, derivada do [Backspace](https://github.com/TheZwiss/backspace).
Reúne espaços e canais, conversas privadas, voz e vídeo em um servidor
selecionado, com contas nativas. Consulte [package.json](package.json) para ver a
versão do código-fonte;
baixe apenas as compilações presentes nas releases publicadas.

## Comece por aqui

**Quer participar de uma comunidade?** Você não precisa hospedar um servidor:

1. Peça à comunidade o endereço da instância, como `https://chat.example.com`.
2. Abra o endereço no navegador ou baixe o aplicativo para computador ou Android em [Releases](https://github.com/bernardokcosta/veyvox/releases).
3. Entre ou cadastre-se conforme as regras da instância e use os convites para participar dos espaços.

**Quer hospedar sua própria instância?** Siga [Instalação](#instalação).
**Já utiliza este fork?** Leia primeiro [Atualização de uma instalação existente](#atualização-de-uma-instalação-existente).

## Recursos

- **Chat e organização:** espaços, canais, cargos e permissões específicas; Markdown, respostas, reações, anexos, busca e indicadores de mensagens não lidas.
- **Conversas privadas:** amigos, mensagens diretas e DMs em grupo; chamadas opcionais de voz/vídeo.
- **Voz, vídeo e compartilhamento de tela:** integrados, com [mediasoup](https://mediasoup.org/); controles de qualidade, volume por pessoa/transmissão, push-to-talk e supressão de ruído. A disponibilidade depende do servidor, sistema, navegador e hardware.
- **Minijogos e soundboard:** jogue minijogos em plugins, como Juno, nos canais de voz dos espaços e use atalhos pessoais para sons.
- **25 idiomas de interface:** seleção automática pelo sistema ou escolha manual, incluindo português brasileiro e árabe com escrita RTL.
- **Computador, celular e navegador:** aplicativos nativos em Rust para Windows, macOS, Linux e Android, e uma página para o navegador que pode ser instalada no celular.
- **Ferramentas de administração:** controles de cadastro/moderação, snapshots SQLite, backup/restauração e identificação da versão do código-fonte.

## Aplicativo para computador

Use [Releases](https://github.com/bernardokcosta/veyvox/releases) para escolher uma compilação **publicada** para sua máquina:

| Plataforma | Padrões dos instaladores (`<version>` é a versão publicada) | Observações |
| --- | --- | --- |
| Windows | `Veyvox-<version>-win-x64.exe` / `-win-arm64.exe` | Escolha sua arquitetura; em caso de dúvida, use x64. Os instaladores não têm assinatura Authenticode. |
| Linux | `Veyvox-<version>-linux-x86_64.AppImage` / `-linux-arm64.AppImage`; `-linux-amd64.deb` / `-linux-arm64.deb`; `-linux-x86_64.rpm` / `-linux-aarch64.rpm` | AppImage, pacote Debian ou RPM; exige glibc 2.35 ou mais nova (Ubuntu 22.04, Debian 12, Fedora 36). Os pacotes não são assinados. |
| macOS | `Veyvox-<version>-mac-arm64.dmg` / `-mac-x64.dmg` | Apple Silicon ou Intel, macOS 12.3 ou mais novo. Assinatura ad-hoc, sem notarização; as atualizações exigem download manual. |

O aplicativo pede o endereço da sua instância. Não é necessária uma conta central
do Veyvox nem um servidor público padrão. Os arquivos `latest*.yml` e
`veyvox-update.json` servem para as atualizações e não são instaladores. As releases antigas mantêm seus nomes originais.

Consulte [como o aplicativo é feito e empacotado](docs/systems/clients.md#packages) e [o que protege suas atualizações](docs/systems/clients.md#new-versions-of-the-app).

## Celular

**Android:** baixe o `Veyvox-<version>-android.apk` na mesma página de
[Releases](https://github.com/bernardokcosta/veyvox/releases). O
[aplicativo Android](docs/systems/mobile-native.md) é nativo, para o Android 9 ou
mais recente, com chat, chamadas de voz e vídeo, câmera, jogos e compartilhamento a
partir de outros aplicativos; o compartilhamento de tela exige Android 10. Para
receber notificações com o aplicativo fechado é preciso um aplicativo que as entregue
por [UnifiedPush](https://unifiedpush.org/), como o ntfy.

**iPhone e outros celulares:** abra sua instância no navegador e use
**Adicionar à tela inicial / Instalar**, quando disponível. No celular, a página tem o
mesmo layout do aplicativo Android e guarda as mensagens que você escreve sem conexão até
que ela volte. Veja também o [layout para celulares](docs/systems/mobile-ui.md).

## Instalação

### Nova instância auto-hospedada

Você precisa de uma máquina Linux (amd64 ou arm64) com Docker e de um domínio que leve
até ela. Recomenda-se Docker Engine 24 ou superior. O instalador oferece os modos
completo, proxy reverso existente e túnel:

```bash
git clone https://github.com/bernardokcosta/veyvox.git
cd veyvox
./install.sh
```

O instalador orienta a configuração, cria os segredos e inicia os serviços.
Proteja o primeiro cadastro: **a primeira conta cadastrada torna-se administradora
da instância**. Não existe usuário ou senha padrão.

Abra estas portas no firewall do seu provedor e encaminhe-as no roteador:

| Porta | Para |
| --- | --- |
| `80/TCP`, `443/TCP` | a página e a API, com HTTPS pelo Caddy (modo completo) |
| `50000/UDP`, `50000/TCP` | voz, vídeo e compartilhamento de tela |
| `7777/UDP` | jogos em tempo real |
| `7778/UDP` | opcional: só para jogos que conectam os jogadores diretamente |

Os clientes se conectam diretamente às três últimas linhas. **Essas portas não passam por
túnel, proxy reverso nem Cloudflare**: se o seu domínio leva a um deles, defina
`MEDIA_PUBLIC_HOST` e `GAME_PUBLIC_HOST` no `.env` com um endereço que chegue à máquina.
Sem isso, tudo funciona, menos voz, vídeo e jogos em tempo real. Um proxy reverso seu
precisa encaminhar o tráfego WebSocket.

Tudo roda em um único contêiner, com a imagem `ghcr.io/bernardokcosta/veyvox`. Dentro
dele o servidor escuta na porta `3000`, só para o proxy. O restante está em
[implantação e configuração](docs/systems/deployment.md) e em [`.env.example`](.env.example).

### Atualização de uma instalação existente

No diretório da instância:

```bash
./update.sh --check
./update.sh
```

O script copia o banco, busca a versão mais nova, reinicia o servidor e volta à versão
anterior se a nova não ficar saudável. De vez em quando, copie `data/` e `.env` para outra
máquina: as cópias do banco não incluem os uploads.

**A partir da 1.18:** o mesmo comando leva a instância para o novo servidor. Contas,
mensagens, arquivos e sessões continuam, o banco antigo é mantido sem alterações e o seu
proxy pode continuar usando o nome `backspace`. Depois, abra as portas acima. Os detalhes, o
que fazer se o processo parar e como voltar estão em
[From 1.x](docs/systems/deployment.md#4-from-1x) (em inglês). Instâncias anteriores à 1.18.3
precisam passar antes pela 1.18.7.

**Não** clone em outra pasta, não use `--remove-orphans` e não inicie outra stack com os
mesmos dados.

O aplicativo para Windows e o AppImage se atualizam sozinhos. O `.deb`, o `.rpm` e o aplicativo
para macOS avisam que há uma versão nova, e você a instala. O aplicativo traz as configurações e
a sessão das versões antigas.

Consulte [novas versões do aplicativo](docs/systems/clients.md#new-versions-of-the-app) e
[backup/restauração](docs/systems/deployment.md#5-backups) para conhecer os detalhes.

## Desenvolvimento

O servidor, a página e os aplicativos precisam do [Rust](https://rustup.rs); `rust-toolchain.toml`
escolhe a versão. Os scripts precisam do **Node.js 22.22.2+ (22.x), 24.15.0+ (24.x) ou 26+** e do
**pnpm 10**; o arquivo `.nvmrc` e o CI selecionam Node 24.

```bash
rustup target add wasm32-unknown-unknown   # para a página
pnpm install --frozen-lockfile
cp .env.example .env
# Defina JWT_SECRET com um valor seguro de pelo menos 32 caracteres.
# Exemplo de gerador: openssl rand -hex 32
pnpm dev
```

No PowerShell, use `Copy-Item .env.example .env` em vez de `cp`. O `pnpm dev`
compila a página e executa o servidor em `http://localhost:3005`, que a entrega. Depois de uma
mudança na página, `pnpm dev:web` a compila de novo para o servidor em execução;
`pnpm dev:server` a deixa de fora. Voz e vídeo precisam uma vez de um compilador C++ e do Python:
`cargo build -p veyvox-media` (Linux e macOS; no Windows, use o WSL).

O aplicativo para computador é `cargo run -p veyvox-desktop`. O que as chamadas e os jogos dele
exigem a mais está em [clients.md](docs/systems/clients.md), e o aplicativo Android em
[mobile-native.md](docs/systems/mobile-native.md).

```bash
pnpm build                 # a página, em target/page
cargo test --locked
cargo clippy --all-targets --all-features --locked -- -D warnings
pnpm lint
pnpm check:i18n            # os textos em todos os idiomas
pnpm test:tooling
pnpm test:browser          # a página em um navegador; precisa de cargo build -p veyvox e da página
pnpm gen-icons
```

Tudo é um único workspace Rust em `crates/`: o servidor, com SQLite e mediasoup, e os clientes,
cujas telas são escritas uma só vez com [Dioxus](https://dioxuslabs.com) para computadores,
celulares e o navegador, onde rodam como WebAssembly. Leia [AGENTS.md](AGENTS.md) e a
[especificação do subsistema](docs/systems/) antes de mudar o comportamento.
Os comandos de desenvolvimento local não implicam implantação em produção.

## Privacidade e segurança

Auto-hospedagem dá ao operador controle sobre os dados da instância, mas não
garante criptografia de ponta a ponta. Esta versão **não promete E2EE**: é preciso
confiar no operador da instância à qual você se conecta. Diagnósticos
e registros de moderação têm os limites descritos em
[diagnósticos](docs/systems/diagnostics.md). Consultas opcionais de atualização,
embeds, recursos de atividade e integrações podem contatar os respectivos
serviços; não presuma que todas as operações permanecem offline.
O aplicativo para computador guarda sua sessão no chaveiro do sistema, o aplicativo
Android a criptografa com uma chave que fica no celular, e o navegador a mantém no
armazenamento da página.

Relate vulnerabilidades de forma privada pelo fluxo de avisos de segurança do
GitHub, e não em uma issue pública. Consulte [SECURITY.md](SECURITY.md) e os
[pacotes do aplicativo](docs/systems/clients.md#packages) para os limites de
verificação e assinatura.

## Origem, créditos e licença

Veyvox é um **fork comunitário mantido de forma independente** do
[Backspace original](https://github.com/TheZwiss/backspace), criado por
**Jannis Braun (TheZwiss)**. Agradecemos ao Jannis e a **todos os contribuidores
do projeto original** pela base que tornou este trabalho possível.

A manutenção, as mudanças deste fork e a nova identidade visual do Veyvox são
independentes. Não se trata de uma mudança oficial de nome do projeto original,
de uma release do upstream nem de uma declaração de endosso ou afiliação.
As artes do Veyvox foram fornecidas pelo mantenedor deste fork, sem atribuí-las
ao criador original.

O código é distribuído sob a **[GNU AGPL-3.0-only](LICENSE)**. Preserve os avisos
originais de direitos autorais e licença; os componentes de terceiros mantêm
suas próprias licenças, registradas em [NOTICE](NOTICE). Se você operar um serviço
de rede modificado, ofereça seu código-fonte correspondente completo;
`VEYVOX_SOURCE_URL` deve identificar o código que está realmente em execução.
As condições comerciais separadas do upstream não concedem uma licença comercial
para este fork independente nem direitos sobre as marcas do projeto original.

Agradecemos também aos contribuidores de Dioxus, Blitz, Skia, mediasoup, WebRTC, LiveKit,
Chromium Embedded Framework, Tailwind, às fontes incluídas e a todo o ecossistema de código
aberto.
