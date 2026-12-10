# Plataforma de Plugins de Jogos no Veyvox & Extração do Juno

**Data:** 2026-12-09
**Status:** Aprovado pelo usuário em 2026-12-09
**Repositórios envolvidos:**
- `bernardokcosta/veyvox` (plataforma de jogos + UI + painel admin/espaço + migração)
- `bernardokcosta/Juno` (jogo Juno extraído como plugin oficial + versão standalone no GitHub Pages)

---

## 1. Intenção e Porquê

Manter o código-fonte, assets, regras e testes de cada minigame diretamente dentro do monorepo do Veyvox não escala: cada novo jogo incha o repositório principal, acopla o ciclo de release do Veyvox ao ciclo dos jogos e impede que outras pessoas desenvolvam e distribuam jogos para instâncias Veyvox.

Este projeto transforma o Veyvox em uma **plataforma extensível de jogos em canais de voz**, onde:
1. O **Juno é 100% extraído** do repositório do Veyvox para `github.com/bernardokcosta/Juno` (licença **GNU AGPL-3.0-only**, a mesma do Veyvox).
2. Qualquer desenvolvedor pode criar um jogo em um repositório público (ex.: GitHub) expondo um `manifest.json` e um pacote pré-compilado (backend + frontend).
3. **Administradores da instância** gerenciam quais jogos estão instalados na instância (adicionar por URL do `manifest.json`, remover, atualizar manualmente ou automaticamente), com o **Juno pré-configurado por padrão** (e removível).
4. **Administradores de cada espaço** escolhem quais dos jogos instalados na instância ficam habilitados naquele espaço.
5. Para quem joga Juno dentro do Veyvox, **a experiência continua 100% idêntica à de hoje** — sem regressões visuais, sonoras, de jogabilidade ou de histórico de XP/ranking.
6. O repositório `bernardokcosta/Juno` também publica uma **versão standalone jogável no GitHub Pages** (sem Veyvox e sem banco/ranking), permitindo criar salas e convidar amigos por código.

---

## 2. Objetivos, Não-Objetivos e Anti-Objetivos

### Objetivos
- **Zero código específico do Juno no Veyvox** após a migração (nenhuma rota `/juno`, componente `Juno*`, tabela `juno_*` hardcoded ou asset em `public/games/juno`).
- **Instalação, remoção e atualização em runtime** (incluindo produção em Docker, sem toolchain de build no container e sem reiniciar o servidor).
- **Atualização automática** quando uma nova versão for publicada no GitHub do jogo + botão manual **Atualizar** no painel da instância.
- **Governança em dois níveis**:
  - *Instância* (`Configurações da Instância → Jogos`): cadastra/remove URLs de `manifest.json`, controla auto-update e atualizações.
  - *Espaço* (`Configurações do Espaço → Jogos`): apenas habilita/desabilita jogos já instalados na instância.
- **Juno como jogo padrão removível**: novas instâncias (e instâncias migradas) vêm com a URL do `manifest.json` do Juno pré-registrada; se o admin remover explicitamente, o Veyvox não reinstala automaticamente.
- **Preservação de histórico**: todo XP, vitórias e rodadas já registrados em `juno_*` no SQLite são migrados para o sistema genérico de progressão de jogos sem perda de dados.
- **Menu de jogos renovado** (`GamesPicker`) seguindo o design system **Aether Drift**, removendo os placeholders *Jolf / Juns / Jace*.
- **Repositório `bernardokcosta/Juno` completo**: licença AGPL-3.0, README caprichado, CI de build/release do plugin, e deploy automático da versão standalone no GitHub Pages.

### Não-Objetivos
- Não criar uma loja/marketplace centralizada hospedada (admins colam a URL do `manifest.json` diretamente).
- Não rodar compilação (`pnpm install` / `tsc` / `vite build`) dentro do container do Veyvox em produção.
- Não oferecer ranking, contas ou persistência na versão GitHub Pages do Juno.
- Não permitir que administradores de espaço instalem URLs arbitrárias de jogos (apenas o admin da instância confia em código de terceiros).

### Anti-Objetivos (o que conta como falha mesmo se "funcionar")
- Qualquer regressão perceptível jogando Juno no Veyvox (cartas especiais, duos, empilhamento, bots, música pausando fora de foco/modais/deafen, SFX respeitando volume/dispositivo, preferências de idioma/volume, mobile + desktop, XP/ranking).
- Expor o token JWT ou o `localStorage` do usuário do Veyvox ao código frontend de um jogo de terceiro.
- Quebrar a CSP estrita do Veyvox (`script-src 'self'`) ou exigir rebuild do container Docker para instalar um jogo.

---

## 3. Tamanho do Trabalho e Fases

Este é um **projeto grande** (envolve dois repositórios, migração de banco de dados, novo subsistema de plugins no servidor e no cliente, UI em 3 lugares e modo P2P standalone). Ele se divide naturalmente em 3 fases sequenciais:

1. **Fase 1 — Plataforma de Plugins de Jogos no Veyvox**: contrato `manifest.json`, `GamePluginManager` no servidor, schema/migração genérica de jogos e progressão, rotas REST/WS, ponte `iframe` + SDK, novo `GamesPicker`, painéis de Jogos (Instância e Espaço), `GameSession`/`GameTile`/`GameStage` genéricos e atualização de `docs/systems/` e CSP.
2. **Fase 2 — Extração do Juno para `bernardokcosta/Juno` e Limpeza do Veyvox**: criar estrutura do repo `Juno` (AGPL-3.0, README, workflows), portar motor/UI/assets para o contrato do plugin, publicar release inicial com `manifest.json`, apontar o default do Veyvox para ele, validar paridade 100% + migração de XP, e remover todos os arquivos legados do Juno do Veyvox.
3. **Fase 3 — Juno Standalone no GitHub Pages**: adicionar o transporte WebRTC P2P + tela de criar/entrar por código no `packages/web` do repo `Juno` e configurar o deploy automático no GitHub Pages.

---

## 4. Abordagens Consideradas e Decisão

### Abordagem 1 (Escolhida): Plugin Dual-Bundle (`server.mjs` + frontend isolado em `iframe` sandboxed same-origin)
- O jogo publica no GitHub um `manifest.json` apontando para um bundle pré-compilado (`server.mjs` + `web/`), baixado pelo servidor do Veyvox para `data/games/<gameId>/<version>/` com verificação SHA-256.
- O backend carrega `server.mjs` dinamicamente e injeta um `GameHostContext` (identidade autenticada, presença na voz, invalidação WS, progressão/XP genérica).
- O frontend do jogo é servido pelo próprio servidor do Veyvox (`/api/games/:gameId/assets/*`) dentro de um `<iframe sandbox="allow-scripts">` (sem `allow-same-origin`), comunicando-se via ponte `postMessage`.
- **Por que escolhida:** isolamento real (sem acesso ao JWT/DOM/CSS do Veyvox), liberdade total de stack frontend para terceiros, compatível com CSP `script-src 'self'` e Docker, hot-swap limpo em atualizações, e o mesmo frontend do Juno roda tanto no Veyvox quanto no GitHub Pages.

### Abordagem 2 (Descartada): Plugin ESM In-Process (módulo montado direto no DOM do Veyvox)
- Eliminaria a ponte `postMessage`, mas exporia sessão/JWT a scripts de terceiros, causaria vazamento de CSS/estado e acoplaria todos os jogos à stack React/Tailwind do Veyvox.

### Abordagem 3 (Descartada): Microsserviços Externos
- O jogo rodaria em um servidor hospedado pelo autor. Quebra o princípio self-hosted do Veyvox e impede distribuição puramente via GitHub.

---

## 5. Arquitetura da Plataforma no Veyvox

### 5.1. Contrato do `manifest.json`

Publicado em URL pública (ex.: `https://raw.githubusercontent.com/bernardokcosta/Juno/main/manifest.json`):

```json
{
  "schemaVersion": 1,
  "id": "juno",
  "name": "Juno",
  "version": "1.0.0",
  "description": "Jogo de cartas para canais de voz (2–6 jogadores).",
  "author": "bernardokcosta",
  "license": "AGPL-3.0-only",
  "homepage": "https://github.com/bernardokcosta/Juno",
  "minPlayers": 2,
  "maxPlayers": 6,
  "capabilities": {
    "ranking": true,
    "bots": true
  },
  "bundle": {
    "url": "https://github.com/bernardokcosta/Juno/releases/download/v1.0.0/juno-plugin-1.0.0.tar.gz",
    "sha256": "<hex-64>",
    "sizeBytes": 12345678
  },
  "entry": {
    "server": "server.mjs",
    "client": "web/index.html",
    "icon": "web/icon.webp",
    "cover": "web/cover.webp"
  }
}
```

Regras de validação do manifest:
- `id`: `^[a-z0-9][a-z0-9-]{1,31}$` (único por instância; instalar URL com `id` já ocupado por outra URL é rejeitado com erro claro).
- `version`: SemVer válido; atualizações exigem versão estritamente maior ou explícito force-reinstall.
- `bundle.url` e `manifestUrl`: validados pelo limite anti-SSRF existente do Veyvox (apenas `https:` em produção; `http://127.0.0.1`/`localhost` permitido apenas em modo dev para testes locais).
- Tamanho máximo do bundle configurável (padrão seguro: 100 MB descompactado, proteção contra zip/tar-slip e symlinks).
- Integridade obrigatória: download do `.tar.gz` é verificado contra `bundle.sha256` antes de extrair para `data/games/<id>/<version>/`.

### 5.2. Armazenamento e Ciclo de Vida no Servidor (`GamePluginManager`)

- **Diretório persistente:** `data/games/<gameId>/<version>/` (dentro de `/app/data` no Docker — sobrevive a recriação de container).
- **Bootstrap:** ao subir o servidor:
  1. Se o registro `default_games_seeded` ainda não existe em `instance_settings`, registra a URL padrão do Juno (`DEFAULT_JUNO_MANIFEST_URL`, configurável via env opcional) e dispara a instalação assíncrona (fail-soft: se o servidor iniciar offline, o Veyvox sobe normalmente e registra o status `pending`/`error` para retry posterior).
  2. Para cada jogo em `installed_games` com versão baixada em disco, carrega `server.mjs` via `import(pathToFileURL(...))` e registra no `GamePluginManager`.
- **Atualização automática com drenagem de partidas em andamento:**
  - Um agendador leve no servidor verifica os `manifestUrl` dos jogos com `autoUpdate = 1` periodicamente (padrão: a cada 6 horas, respeitando `ETag` / `If-None-Match` e backoff em falhas).
  - Quando detecta `manifest.version > installed.version`: baixa e verifica a nova versão em `data/games/<id>/<newVersion>/`, valida que o módulo `server.mjs` carrega corretamente e atualiza `activeVersion` para **novas salas** imediatamente.
  - **Drenagem multi-versão:** salas que já estavam em andamento continuam rodando na instância da versão anterior (com seus próprios assets em `/api/games/:gameId/v/:version/assets/*`) até terminarem naturalmente; assim que a última sala da versão antiga encerrar, o `GamePluginManager` faz `dispose()` da versão antiga e remove o diretório antigo do disco.
  - Em caso de falha no download/verificação/load, a versão atual continua rodando intacta e o erro aparece no painel Admin (`lastError`).
- **Remoção pelo admin da instância:** encerra mesas ativas daquele jogo, descarrega o módulo, remove `data/games/<id>/` e remove o registro em `installed_games` (preservando ou opcionalmente mantendo `game_player_stats` históricos, nunca apagando dados de outros jogos). Se era o Juno padrão, não o recadastra no próximo boot porque `default_games_seeded` já está marcado.

### 5.3. Contrato do Backend do Plugin (`VeyvoxGameServerPlugin`)

O `server.mjs` de cada jogo exporta `createGamePlugin(host: GameHostContext): VeyvoxGameServerPlugin`:

- **O que o Host (`GameHostContext`) fornece ao plugin:**
  - `getChannelSpaceId(channelId): string | null`
  - `isUserInVoice(channelId, userId): boolean`
  - `notifyChannel(channelId): void` — dispara WS `{ type: 'game_updated', channelId, gameId }` via `sendToChannel` (filtrado por `VIEW_CHANNEL`).
  - `getProfiles(spaceId, userIds): Record<string, SanitizedProfile>` — perfis e apelidos atuais do espaço.
  - `progression`:
    - `settleRound(input)` — transação atômica idempotente em `game_round_results`, `game_round_participants` e `game_player_stats` (automaticamente escopada ao `gameId` do plugin!).
    - `readRanking(spaceId, userId, { limit, offset })` — paginação + `me` com `rank()` SQL.
  - `log`: logger escopado ao `gameId`.
- **O que o Plugin (`VeyvoxGameServerPlugin`) implementa:**
  - `getState(roomId, channelId, userId, query): unknown` — retorna snapshot privado para o jogador/espectador de uma sala específica (várias salas/jogos podem coexistir no mesmo canal de voz).
  - `handleCommand(roomId, channelId, userId, body, query): unknown` — processa comandos (`create`, `join`, `play`, etc.).
  - `listRooms(channelId): GameRoomSummary[]` — lista todas as salas ativas daquele jogo no canal de voz (com `roomId`, `gameId`, `version`, `phase`, `playerCount`, `maxPlayers`, `hostName`) para renderizar tiles no mosaico e a seleção "Entrar em sala existente / Criar nova sala" no `GamesPicker`.
  - `tick(): void` — chamado a cada 1 segundo pelo loop único do `GamePluginManager` (timers, bots, expiração, retry de settlement).
  - `dispose(): void` — limpeza ao descarregar/atualizar ou fechar o servidor.

*Nota de segurança:* plugins backend rodam no processo Node do Veyvox (por isso apenas o **admin da instância** pode adicionar URLs de `manifest.json`, com aviso claro de confiança no painel). O `GameHostContext` não expõe acesso direto ao banco ou segredos da instância — apenas as operações escopadas ao jogo.

### 5.4. Banco de Dados e Migração do Histórico do Juno

Novas tabelas em `packages/server/src/db/schema.ts` (via `db:generate`):
1. `installed_games`:
   - `id` (PK), `manifestUrl` (unique), `name`, `version`, `description`, `author`, `license`, `minPlayers`, `maxPlayers`, `iconPath`, `coverPath`, `bundleSha256`, `autoUpdate` (default 1), `enabledByDefault` (default 1), `status` (`installed` | `installing` | `error`), `lastError`, `manifestEtag`, `installedAt`, `updatedAt`, `lastCheckedAt`.
2. `space_enabled_games`:
   - `(spaceId, gameId)` PK, `enabled` (boolean), `updatedAt`.
   - Regra de resolução: se existe linha para `(spaceId, gameId)`, usa `enabled`; se não existe linha ainda, herda `installed_games.enabledByDefault` (assim o Juno padrão já aparece habilitado nos espaços existentes e novos, e o admin do espaço pode desabilitar com um clique).
3. `game_round_results`, `game_round_participants`, `game_player_stats`:
   - *(Decisão técnica do design)* Schema 100% genérico (sem colunas específicas do Juno): acrescido de `gameId` nas chaves primárias e índices (`(gameId, roundId)`, `(gameId, spaceId, userId)`), `place` aceitando qualquer inteiro `>= 1`, `team` opcional e `score` (inteiro opcional, substituindo `card_count`).
   - **Modelo de confiança de `host.progression.settleRound`:** *(Decisão técnica do design)* a fórmula de XP e colocações vive no plugin `server.mjs` de cada jogo (ex.: `junoStandings.ts` vai para `bernardokcosta/Juno`); o Veyvox valida invariantes genéricos (`roundId` idempotente, `xp >= 0` inteiro, `place >= 1`, usuários reais não-bot/não-deletados pertencentes ao espaço, `outcome` em `completed | abandoned | unranked`) e grava em transação atômica.
   - **Migração de dados:** copia automaticamente todas as linhas de `juno_round_results`, `juno_round_participants` (`card_count` → `score`) e `juno_player_stats` para `game_*` com `gameId = 'juno'`, preservando 100% do XP, vitórias, colocações e times; remove as tabelas antigas `juno_*`.
   - `tombstoneUser()` passa a limpar `game_round_participants` e `game_player_stats` para todos os `gameId`.
4. `instance_settings`: adiciona flag `defaultGamesSeeded` (boolean, default 0) para controlar o seed único do Juno padrão.

### 5.5. Rotas REST e WebSocket

- **Admin da Instância (`authenticate` + `requireAdmin`):**
  - `GET /api/admin/games` — lista jogos registrados, versões, status e erros.
  - `POST /api/admin/games` — recebe `{ manifestUrl }`, valida, baixa, verifica SHA-256 e ativa em runtime.
  - `PATCH /api/admin/games/:gameId` — atualiza `autoUpdate` / `enabledByDefault`.
  - `POST /api/admin/games/:gameId/update` — força verificação e atualização imediata pelo `manifestUrl`.
  - `DELETE /api/admin/games/:gameId` — descarrega e remove o jogo da instância.
- **Admin do Espaço (`authenticate` + permissão `MANAGE_SPACE`):**
  - `GET /api/spaces/:spaceId/games` — lista jogos instalados na instância + se estão habilitados no espaço.
  - `PATCH /api/spaces/:spaceId/games/:gameId` — `{ enabled: boolean }`.
- **Jogadores em Canal de Voz (`authenticate` + membro + `VIEW_CHANNEL` + `CONNECT` + na sala de voz):**
  - `GET /api/spaces/:spaceId/games/available` — jogos habilitados no espaço + metadados públicos (nome, descrição, ícone, capa, min/max jogadores, capabilities).
  - `GET /api/channels/:channelId/games` — lista todas as salas ativas de todos os jogos naquele canal de voz (`GameRoomSummary[]`, incluindo `roomId`, `gameId`, `version`, `phase`, `playerCount`, `maxPlayers`), usadas no mosaico e no `GamesPicker`.
  - `POST /api/channels/:channelId/games/:gameId/rooms` — cria uma nova sala na `activeVersion` do jogo e retorna `{ roomId, version, snapshot }`.
  - `GET /api/channels/:channelId/games/:gameId/rooms/:roomId` — lê snapshot privado da sala (roteado para a `version` pinada daquela sala; mantém rate limit dedicado de 1000/min/endereço).
  - `POST /api/channels/:channelId/games/:gameId/rooms/:roomId` — envia comando para a sala (roteado para a `version` pinada daquela sala; mantém limites de 5 creates/min e 60 ações/min por conta).
  - `GET /api/spaces/:spaceId/games/:gameId/ranking` — ranking paginado + `me` (mesmas garantias atuais).
- **Assets do Jogo (estático pinado por versão):**
  - `GET /api/games/:gameId/v/:version/assets/*` — serve arquivos de `data/games/<gameId>/<version>/web/` com headers de segurança dedicados (`frame-ancestors 'self'`, `Cache-Control: public, max-age=31536000, immutable` para assets versionados, prevenção de path traversal).
  - `GET /api/games/:gameId/icon` e `/cover` — atalhos da versão ativa para o `GamesPicker` e painéis de configuração.
- **WebSocket:**
  - `ready` passa a anunciar `supportsGames: true` (substituindo `supportsJuno`).
  - Novo evento de canal: `{ type: 'game_updated', channelId, gameId, roomId }` (e `roomListChanged?: boolean` quando uma sala abre/fecha no canal).
  - Novo evento de espaço/instância: `{ type: 'space_games_updated', spaceId }` para atualizar o `GamesPicker` ao vivo quando o admin habilita/desabilita ou instala/remove um jogo.

### 5.6. Isolamento Frontend, CSP e Ponte SDK (`postMessage`)

- **CSP e Isolamento:** *(Decisão técnica do design)*
  - App principal: `frame-src` adiciona `'self'` (mantendo `script-src 'self' 'wasm-unsafe-eval'`).
  - Rota `/api/games/:gameId/v/:version/assets/*`: envia `frame-ancestors 'self'` e, como o `iframe` usa origem opaca (`sandbox="allow-scripts"` sem `allow-same-origin`), emite a **origem explícita do servidor** (em vez de `'self'`) em `script-src`, `style-src`, `img-src` e `media-src` para que os próprios arquivos do jogo carreguem normalmente sem abrir mão do isolamento opaco.
- **Iframe:**
  - `<iframe src="/api/games/<gameId>/v/<version>/assets/index.html" sandbox="allow-scripts" />`
  - Sem `allow-same-origin`: o jogo roda em origem opaca, incapaz de ler `localStorage`, cookies, DOM ou token JWT do Veyvox.
  - Só é montado depois que o usuário clica explicitamente para **Entrar na sala de jogo** (como assistir uma transmissão de tela). Enquanto estiver conectado àquela sala, permanece montado mesmo minimizado (para continuar recebendo alertas/SFX da própria partida); quem não entrou na sala não monta o `iframe` nem ouve nenhum som do jogo.
- **Ponte `VeyvoxGameBridge` (protocolo versionado v1 via `postMessage`):**
  - **Host → Jogo:**
    - `host:init`: `{ protocolVersion: 1, gameId, version, roomId, channelId, spaceId, user: { id, username, displayName, avatarUrl }, locale, reducedMotion, audio: { deafened, sfxVolume }, focused, capabilities }`
    - `host:ws_invalidated`: `{ channelId, gameId, roomId }` (quando chega `game_updated` no WS)
    - `host:audio_changed`: `{ deafened, sfxVolume }`
    - `host:focus_changed`: `{ focused }` (controla pausa de música exatamente como hoje — considera foco no mosaico, visibilidade da aba/janela, modais globais, soundboard, screen-share setup, incoming call, mobile stack)
    - `host:locale_changed`: `{ locale }`
    - `host:api_response`: resposta de requisição proxyada
    - `host:storage_response`: resposta de leitura/escrita de preferências
  - **Jogo → Host:**
    - `game:ready`: sinaliza que o iframe terminou de montar
    - `game:api_request`: `{ requestId, endpoint: 'state' | 'command' | 'ranking', method, query, body }` — o host executa o `fetch` autenticado para `/api/channels/:channelId/games/:gameId/rooms/:roomId` (ou ranking) e devolve o resultado. O jogo nunca vê o JWT.
    - `game:storage_get` / `game:storage_set`: persiste preferências do usuário sob `veyvox-game-pref:<gameId>:` no `localStorage` do host (para `gameId === 'juno'`, migra automaticamente `backspace-juno-preferences` na primeira leitura).
    - **Ponte de Áudio pelo `AudioManager` do Host:** *(Decisão técnica do design)* `game:audio_play_sfx { assetPath, volume }`, `game:audio_music_play { assetPath, volume, loop }`, `game:audio_music_pause`, `game:audio_music_volume { volume }`. O host resolve `assetPath` estritamente dentro de `/api/games/<gameId>/v/<version>/assets/` e reproduz pelo `AudioManager` existente — garantindo 100% de paridade de `outputDeviceId`, limiter, deafen, volume global de SFX e música pausada fora de foco, mesmo com o `iframe` em origem opaca.
    - `game:leave_room` / `game:minimize`: sai da sala de jogo (desmontando o iframe e parando sons) ou volta ao mosaico mantendo a sessão ativa (sem desconectar da voz).

### 5.7. Interface do Usuário (Aether Drift)

Todas as novas telas seguem estritamente o design system **Aether Drift** (`docs/systems/design-system.md`): superfícies flutuantes em `.glass*`, inputs em `.input-standard` / `.input-search` (sem bordas em repouso), acento primário `#7c6cf6`, e 100% localizado nos catálogos i18n (`check:i18n` verde).

1. **Menu de Jogos (`GamesPicker`):**
   - Remove completamente `ComingSoonTile` (*Jolf / Juns / Jace*).
   - Layout renovado com cards modernos usando a arte de capa (`cover`) e ícone (`icon`) do jogo, título, descrição curta e faixa de jogadores (ex.: `2–6`).
   - Ao selecionar um jogo que já possui salas ativas no canal de voz, oferece escolha limpa entre **Entrar em uma sala existente** (mostrando lista de salas abertas com contagem de jogadores/fase) ou **Criar nova sala**. Se não houver salas abertas, cria e entra direto.
   - Estado vazio elegante caso nenhum jogo esteja habilitado no espaço (com dica para o admin habilitar nas configurações do espaço).
2. **Mosaico de Voz (`GameSession`, `GameTile`, `GameStage`) — fluxo estilo "Assistir transmissão":**
   - Substitui `JunoSession`, `JunoTile` e `JunoTable` por equivalentes genéricos que suportam **múltiplas salas/jogos simultâneos** no mesmo canal de voz.
   - No mosaico, cada sala ativa aparece como um card bonito com arte/ícone do jogo, status e botão explícito **"Entrar na sala de jogo"** (igual ao padrão visual de assistir compartilhamento de tela).
   - Quem está na call de voz **não** entra automaticamente nem ouve sons do jogo até clicar em **"Entrar na sala de jogo"** (no mosaico ou via `GamesPicker`). Depois de entrar, mantém a experiência completa de desktop + mobile (`voice-full`), barra de participantes, minimizar para o mosaico e confirmação ao sair da sala (sem sair da voz).
3. **Configurações da Instância → Aba "Jogos" (`GamesPanel`):**
   - Formulário no topo para adicionar jogo via URL do `manifest.json` (com aviso de confiança, pois plugins executam código no servidor).
   - Lista de jogos instalados com ícone, nome, versão instalada, autor, URL do manifest, status (`Instalado`, `Atualizando...`, `Erro`), toggle de **Atualização automática**, toggle **Habilitado por padrão em novos espaços**, botão **Atualizar** (verifica e aplica na hora) e botão **Remover** (com confirmação).
4. **Configurações do Espaço → Aba "Jogos" (`SpaceGamesPanel`):**
   - Posicionada ao lado de Membros, Cargos e Banimentos.
   - Lista os jogos disponíveis na instância com ícone, nome, descrição, faixa de jogadores e switch de **Habilitar / Desabilitar** para aquele espaço.

---

## 6. Repositório `bernardokcosta/Juno`

### 6.1. Estrutura e Licença
- **Licença:** `GNU AGPL-3.0-only` (arquivo `LICENSE` idêntico ao Veyvox).
- **README.md:** apresentação visual do jogo, recursos (cartas especiais, duos, empilhamento, bots, ranking), instruções de como adicionar em qualquer servidor Veyvox (URL do `manifest.json`), link para jogar direto no GitHub Pages, e guia de desenvolvimento/build local.
- **Estrutura de pastas:**
  - `manifest.json` — manifest oficial apontando para a última release + SHA-256.
  - `packages/engine/` — regras puras do Juno (`juno.ts`, `junoBot.ts`, `junoPizza.ts`, `junoStandings.ts`, tipos e testes unitários completos).
  - `packages/server-plugin/` — adapta `packages/engine` ao contrato `VeyvoxGameServerPlugin` + `GameHostContext`, empacotado em um único `server.mjs` (sem dependências runtime externas).
  - `packages/web/` — toda a interface atual do Juno (`JunoTable`, `JunoCard`, efeitos especiais `Pizza`/`Monarch`/`Zika`/`Galinhauves`, `JunoSounds`, `JunoMusic`, `JunoSettings`, regras ilustradas, ranking, assets em `public/`, i18n próprio do Juno), usando uma interface `JunoTransport`:
    - `VeyvoxBridgeTransport`: detecta automaticamente que está dentro do `iframe` do Veyvox e fala com `VeyvoxGameBridge`.
    - `StandaloneP2PTransport`: ativa quando aberto diretamente (ex.: GitHub Pages).
  - `.github/workflows/release.yml` — em push de tag `v*`, testa, builda `server.mjs` + `web/`, empacota `.tar.gz`, gera SHA-256, publica GitHub Release e atualiza `manifest.json`.
  - `.github/workflows/pages.yml` — builda o frontend standalone e publica no GitHub Pages.

### 6.2. Checklist de Paridade 100% no Veyvox
Antes de considerar a Fase 2 concluída, todos estes itens devem se comportar exatamente como hoje no Veyvox:
- [ ] Todas as cartas e regras: clássico 108, `memory`, `intoxicated`, `pizza` (incluindo timeline e overlay de farinha), `monarch`, `zika`, `galinhauves`, empilhamento (`stacking`), modo `duos` (2v2 + `partnerHand`), anúncio JUNO e janela de 10s para report.
- [ ] Bots embutidos (1 a 5), ritmo de 900ms, modo treino sem XP.
- [ ] Áudio: todos os 16 SFX + clipes das cartas especiais + música `charting-the-dark.mp3` pausando automaticamente ao desfocar, abrir modais globais, overlays (soundboard/screen-share/call) ou dar deafen; respeito ao volume global de efeitos e dispositivo de saída.
- [ ] Preferências locais (`backspace-juno-preferences` migradas automaticamente: idioma, dublagem, volume SFX e volume música).
- [ ] XP e ranking por espaço com histórico migrado de `juno_*` preservado.
- [ ] Desktop (mosaico + focado) e Mobile (`voice-full` + pilha de telas).

### 6.3. Modo Standalone no GitHub Pages (Fase 3)
- Ao abrir no GitHub Pages (fora do Veyvox):
  - Tela inicial com visual cósmico do Juno: escolher apelido + **Criar sala** ou **Entrar com código** (código curto de 6 caracteres + link compartilhável `?room=XXXXXX`).
  - O criador da sala roda `packages/engine` localmente como host autoritativo e sincroniza projeções privadas por jogador via **WebRTC DataChannels** (usando biblioteca permissiva MIT/ISC para sinalização P2P, como `trystero` ou `peerjs`).
  - Opções de partida (especiais, empilhamento, duos) e bots funcionam normalmente.
  - Aba de ranking e notificações de XP ficam ocultas (não há banco de dados).
  - Se o host fechar a aba, os demais jogadores recebem aviso claro de que a sala foi encerrada pelo host.

---

## 7. O que fica a cargo do implementador

- Nomes internos de helpers, stores Zustand e organização fina dos arquivos dentro das convenções do Veyvox e do novo repo `Juno`.
- Detalhes visuais finos (espaçamentos, transições, estados de hover/focus) seguindo `docs/systems/design-system.md`.
- Escolha da biblioteca P2P WebRTC (desde que licença permissiva MIT/ISC/Apache-2.0/BSD) para a Fase 3.
- Estratégia de empacotamento do `server.mjs` (ex.: `esbuild` ou `tsup`) para produzir um bundle ESM limpo sem dependências externas.
- Atualização dos documentos em `docs/systems/` (`games-platform.md`, `database.md`, `api.md`, `websocket.md`, `admin.md`, `web-security.md`, `spaces.md` e remoção de `juno.md` do Veyvox).
