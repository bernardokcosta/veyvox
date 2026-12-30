[English](README.md) · **Português (Brasil)**

<div align="center">

<img src="assets/brand/app-icon-1024.png" alt="" width="128" />

# Veyvox

**O lugar do seu grupo para conversar, jogar e passar o tempo, no seu próprio servidor.**

Chat, voz, vídeo, compartilhamento de tela e jogos. Gratuito, de código aberto e auto-hospedado.

[![Versão](https://img.shields.io/github/v/release/bernardokcosta/veyvox?include_prereleases&label=vers%C3%A3o&color=7c6cf6)](https://github.com/bernardokcosta/veyvox/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/bernardokcosta/veyvox/ci.yml?branch=master&label=testes)](https://github.com/bernardokcosta/veyvox/actions/workflows/ci.yml)
[![Licença](https://img.shields.io/badge/licen%C3%A7a-AGPL--3.0-7c6cf6)](LICENSE)

[**Baixar**](https://github.com/bernardokcosta/veyvox/releases) · [**Hospedar o seu**](#hospede-o-seu) · [Documentação](docs/systems/) · [Comparar](docs/comparison.md)

<img src="assets/readme/veyvox.png" alt="Um espaço no Veyvox com os canais, uma conversa e a lista de membros" width="900" />

</div>

## O que é

O Veyvox é uma plataforma de comunicação completa que você mesmo mantém. Não há uma empresa
no meio: as contas, as mensagens e os arquivos ficam no seu servidor, e você decide quem
entra e quais regras valem. Não tem publicidade, rastreamento nem plano pago.

## O que ele tem

| | |
| --- | --- |
| **Chat** | Espaços, canais, cargos e permissões. Respostas, reações, arquivos, figurinhas, GIFs, mensagens fixadas, favoritos e busca. |
| **Conversas privadas** | Amigos, mensagens diretas e grupos, com chamadas. |
| **Voz e vídeo** | Canais de voz com supressão de ruído, push-to-talk e um volume para cada pessoa. |
| **Compartilhamento de tela** | Até 4K e 120 quadros por segundo, conforme o que você permitir e o hardware aguentar. |
| **Jogos e sons** | Jogos para jogar juntos na chamada e um soundboard em cada espaço. |
| **Bots e webhooks** | Uma API aberta com comandos de barra e [exemplos](examples/bots) para começar. |
| **Para quem mantém** | Convites, moderação, limites, backups automáticos, termos próprios e atualização com um comando. |
| **Para todos** | 25 idiomas, tema claro e escuro e a mesma interface em todos os dispositivos. |

## Baixe o aplicativo

Você só precisa do endereço do servidor do seu grupo, como `https://chat.example.com`. Também
dá para simplesmente abri-lo no navegador.

| Sistema | Arquivo em [Releases](https://github.com/bernardokcosta/veyvox/releases) | Requer |
| --- | --- | --- |
| **Windows** | `win-x64.exe`, `win-arm64.exe` | Windows 10 ou mais novo |
| **macOS** | `mac-arm64.dmg` (Apple), `mac-x64.dmg` (Intel) | macOS 12.3 ou mais novo |
| **Linux** | `.AppImage`, `.deb` ou `.rpm`, para x64 e arm64 | glibc 2.35 ou mais nova |
| **Android** | `android.apk` | Android 9 ou mais novo |
| **iPhone e outros** | o endereço no navegador e depois *Adicionar à Tela de Início* | |

Os aplicativos são nativos, sem Electron. Eles não são assinados com um certificado pago, então
o Windows e o macOS podem mostrar um aviso na primeira vez. Os do Windows e o AppImage se
atualizam sozinhos; os outros avisam quando há uma versão nova. Para receber notificações com o
aplicativo Android fechado, é preciso um aplicativo de [UnifiedPush](https://unifiedpush.org/),
como o ntfy.

> [!NOTE]
> Esses aplicativos começam na versão 1.19, que ainda é beta. A última versão estável é a 1.18.

## Hospede o seu

Você precisa de uma máquina Linux (x64 ou arm64; um Raspberry Pi basta para um grupo pequeno)
com Docker e de um domínio que leve até ela:

```bash
git clone https://github.com/bernardokcosta/veyvox.git
cd veyvox
./install.sh
```

O instalador faz algumas perguntas, cria as chaves, obtém um certificado e inicia tudo. **A
primeira conta criada administra o servidor**, então crie a sua logo em seguida.

Abra estas portas no firewall e no roteador:

| Porta | Para |
| --- | --- |
| `80/TCP`, `443/TCP` | a página e a API |
| `50000/UDP`, `50000/TCP` | voz, vídeo e compartilhamento de tela |
| `7777/UDP` | jogos em tempo real |
| `7778/UDP` | só para jogos que conectam os jogadores diretamente |

Voz, vídeo e jogos não passam por túnel, proxy reverso ou Cloudflare. Se o seu domínio leva a um
deles, defina `MEDIA_PUBLIC_HOST` e `GAME_PUBLIC_HOST` no `.env` com um endereço que chegue à
máquina. O restante está em [implantação](docs/systems/deployment.md) e em
[`.env.example`](.env.example).

### Atualizar

```bash
./update.sh --check
./update.sh
```

Ele copia o banco de dados antes e volta para a versão anterior se a nova não funcionar bem. De
vez em quando, copie também `data/` e `.env` para outra máquina: as cópias do banco não incluem
os arquivos enviados.

**A partir da 1.18**, o mesmo comando passa a instância para o novo servidor e mantém contas,
mensagens, arquivos e sessões. Leia antes [From 1.x](docs/systems/deployment.md#4-from-1x). Não
clone em um diretório novo, não use `--remove-orphans` e não inicie uma segunda instância com os
mesmos dados.

## Privacidade e segurança

- **Nada vem para nós.** O projeto não tem contas, telemetria nem servidor central.
- **O operador pode ler as mensagens.** As conexões são criptografadas, mas não há criptografia
  de ponta a ponta. Use servidores de pessoas em quem você confia.
- **Algumas funções se comunicam com terceiros**, como o GitHub para atualizações ou o YouTube
  para vídeos. A [política de privacidade](TERMS.pt-BR.md#política-de-privacidade) lista todos.
- **Achou uma falha?** Avise em particular, como explica o [SECURITY.md](SECURITY.md).

## Termos

O Veyvox é para maiores de idade (18+) e para se divertir junto com outras pessoas. Ele não pode
ser usado para crimes, abusos ou assédio, e o projeto não apoia nada disso. Quem mantém um
servidor é responsável por ele e pode acrescentar termos próprios. Todos aceitam os
[Termos de Uso e a Política de Privacidade](TERMS.pt-BR.md) antes de entrar.

## Como é feito

Um só workspace em Rust, em [`crates/`](crates): o servidor, com SQLite e
[mediasoup](https://mediasoup.org/), e os clientes, com uma interface escrita uma única vez em
[Dioxus](https://dioxuslabs.com) para computadores, Android e navegador. Com
[Rust](https://rustup.rs), Node.js 24 e pnpm 10:

```bash
rustup target add wasm32-unknown-unknown
pnpm install --frozen-lockfile
cp .env.example .env    # depois defina JWT_SECRET, por exemplo com: openssl rand -hex 32
pnpm dev                # http://localhost:3005
```

O restante está em [CONTRIBUTING.md](CONTRIBUTING.md) (em inglês): o aplicativo para computador,
as verificações e como propor uma mudança. [`docs/systems/`](docs/systems/) descreve cada parte, e
[`benchmarks/`](benchmarks) mede quanto um servidor aguenta.

## Ajuda

Dúvidas, ideias e erros vão para as [issues](https://github.com/bernardokcosta/veyvox/issues).
Siga o [código de conduta](CODE_OF_CONDUCT.md). Para assuntos de uma conta ou de conteúdo em um
servidor, fale com quem o mantém: nós não temos acesso a ele.

## Licença e créditos

O Veyvox é um software livre sob a [GNU AGPL-3.0-only](LICENSE). Se você o modificar e oferecer a
outras pessoas pela rede, ofereça também o seu código-fonte; `VEYVOX_SOURCE_URL` diz onde ele
está. Componentes de terceiros mantêm as próprias licenças, listadas em [NOTICE](NOTICE).

<sub>O Veyvox é mantido de forma independente. Ele é derivado do
[Backspace](https://github.com/TheZwiss/backspace), de Jannis Braun (TheZwiss) e colaboradores, a
quem agradecemos pela base, e não é afiliado a esse projeto nem endossado por ele. Obrigado
também a quem faz Dioxus, Blitz, Skia, mediasoup, WebRTC, LiveKit, Chromium Embedded Framework,
Tailwind e as fontes incluídas.</sub>
