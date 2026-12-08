# Juno — Carta Especial Zika (Design)

## Intent
Adicionar a carta especial rara **Zika** ao Juno (113ª carta do baralho completo), jogável sobre qualquer carta sem escolher ou mudar a cor ativa, que expurga todas as cartas não-numéricas da mão do próximo jogador e as substitui aleatoriamente por cartas numéricas (`0–9`) do monte de compras, acompanhada de arte/áudio padronizados e uma interface de troca dinâmica com efeitos e animações.

## Goals & Non-Goals
- **Goals:**
  - Seguir o contrato e padrão das demais cartas raras (`memory`, `intoxicated`, `pizza`, `monarch`), incluindo flag de compatibilidade `?zika=1`, toggle `specials`, conservação estrita do baralho, privacidade de mãos, suporte em bots, regras, testes e i18n.
  - Garantir geometria `720×1056` WebP com máscara de cantos arredondados (raio 66), versão compacta `288px` (`scripts/gen-juno-compact.mjs`), áudio `/sounds/juno_zika.ogg` (Vorbis sem cortes/ganho) e registro de hashes no `manifest.json` e `README.md`.
  - Entregar uma animação de troca rica na mesa (feixe/vórtice neon, cartas voando alvo ↔ monte, partículas e banner) e um showcase privado animado com flip 3D para a vítima ver cada carta especial perdida virar a nova carta normal recebida.
- **Non-Goals:**
  - Não adicionar pausa de servidor (não congela jogadas nem timers).
  - Não criar cartas novas nem violar conservação de 113 instâncias no baralho.
  - Não expor faces das cartas trocadas para adversários ou espectadores.

## Approaches Considered
1. **Abordagem A (Escolhida) — Troca imediata no servidor + espetáculo visual estilo Monarca:**
   - Servidor aplica a troca sincronamente; `lastMove` publica `targetUserId` e `amount` (quantidade trocada) para todos e `zikaSwap?: { removed: JunoCard[]; added: JunoCard[] }` **apenas** para a vítima (privado).
   - *Trade-off:* mantém a fluidez da partida e código enxuto sem novo estado de pausa; a vítima pode agir antes do fim dos ~2.8s de animação.
2. **Abordagem B — Pausa de servidor estilo Pizza Maluca (~3s):**
   - Congela ações da mesa por ~3s durante a animação.
   - *Trade-off:* adiciona máquina de estados de pausa/timer/saída e desacelera turnos mesmo com 0 ou 1 carta trocada.

## Rules & Edge Cases
- **Baralho:** 113 cartas (`JUNO_MAX_DECK_SIZE = 113`) quando todos os humanos na sala declaram `?zika=1` (que exige `monarch=1` → `pizza=1` → `intoxicated=1` → `memory=1`) e `options.specials` está ativo.
- **Legalidade:** joga sobre qualquer cor/face sem escolher ou alterar a cor ativa; não pode ser o descarte inicial; recusada durante `stackDraw > 0`; jogar como última carta vence imediatamente sem acionar a troca.
- **Alvo:** próximo jogador na direção atual (`nextIndex(round, 1)`). A vez passa normalmente para esse jogador logo após a troca.
- **Substituição com conservação:**
  - Identifica todas as cartas não-numéricas da mão do alvo (`!/^\d$/.test(card.face)` — ou seja: `skip`, `reverse`, `draw2`, `wild`, `draw4`, `memory`, `intoxicated`, `pizza`, `monarch`).
  - Busca aleatoriamente até `K` cartas numéricas (`0–9`) no `drawPile`; se faltar, recicla o `discard` (exceto a carta do topo) para o `drawPile` e continua buscando.
  - Remove as `N` cartas especiais correspondentes da mão do alvo (preservando `N <= K` no caso extremo de escassez no monte), insere as `N` cartas `0–9` nos mesmos lugares/mão, devolve as `N` cartas removidas ao `drawPile` e embaralha o `drawPile`.
  - Se o alvo não tiver nenhuma carta especial (`N = 0`), a troca não altera a mão (`amount = 0`) e o efeito exibe mensagem própria ("escapou da Zika").
- **Interações:**
  - `floured`: preservado nas instâncias das cartas existentes.
  - `intoxicated`: erro de 50% não ativa a Zika.
  - `memory` (cego): jogar Zika às cegas limpa a maldição de memória e aplica a Zika normalmente.
  - `reportWindows` / `announced`: o tamanho da mão do alvo não muda; janelas de denúncia não são criadas artificialmente.
- **Bots:** tratam `zika` como carta especial jogável quando não há stack pendente.

## UI, Effects & Media
- **Assets:** `cards/zika.webp` (`720×1056`, raio 66, WebP), `compact/cards/zika.webp` (`288px`), `public/sounds/juno_zika.ogg`.
- **Áudio:** toca `juno_zika.ogg` no bus de efeitos existente quando um `lastMove` novo confirma `card.face === 'zika'`.
- **`JunoZikaEffects`:**
  - **Mesa (todos):** feixe neon + vórtice no assento do alvo, cartas voando em arco do alvo para o monte de compras (com faíscas magenta/violeta) e novas cartas voltando do monte para o alvo (com brilho arco-íris/ciano e anel de impacto), mais banner glassmorphic com o nome do alvo e contagem trocada.
  - **Vítima (`lastMove.zikaSwap`):** strip/card-showcase animado com flip 3D mostrando cada carta especial removida virando a nova carta normal recebida, além de pulso neon temporário nas cartas novas dentro da mão.
  - **`prefers-reduced-motion`:** mantém apenas o banner estático e o resumo estático sem voos ou giros.
- **Regras e i18n:** adicionar Zika em `JunoRules.tsx`, `docs/systems/juno.md`, `docs/systems/sounds.md` e em todos os arquivos de locale (`packages/web/src/locales/*/voice.json`).
