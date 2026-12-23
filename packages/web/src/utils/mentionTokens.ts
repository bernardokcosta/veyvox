/**
 * The client's readers of mention tokens in message content.
 *
 * The scan itself is `splitMentions` in `@veyvox/shared/src/mentions`, the
 * one the server also uses to gate and stamp mass mentions: user tokens
 * (`<@id>`), role tokens (`<@&id>`) and `@everyone` / `@here`, each a mention
 * only outside code (fenced blocks and inline code spans stay text). Every
 * client reader goes through it, so the rendered message
 * (`MarkdownRenderer`), the reply preview (`InlineMessageText`), the mention
 * highlight (`Message`), the composer's labels (`composerMentions`) and the
 * alert rule (`@veyvox/shared/src/messageAlerts`) agree on which native tokens are mentions.
 */
export { splitMentions, type MentionPart } from '@veyvox/shared/src/mentions';
export { contentMentionsAny } from '@veyvox/shared/src/messageAlerts';
