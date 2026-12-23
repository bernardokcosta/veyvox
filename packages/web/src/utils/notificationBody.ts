import type { MessageWithUser } from '@veyvox/shared';
import { parseDmSystemEvent } from '@veyvox/shared/src/dmSystemEvents';
import { OWNER_MENTION_ID } from '@veyvox/shared/src/mentions';
import { webhookCardText } from '@veyvox/shared/src/webhookCards';
import i18n from '../i18n';
import { selectChannelSpace, useSpaceStore } from '../stores/spaceStore';
import { resolveChannelUser } from './channelUser';
import { dmSystemActorName, dmSystemText } from './dmFormatters';
import { replaceEmojiShortcodesInMarkdownSource } from './emojiShortcodes';
import { spaceMemberName } from './identity';
import { splitMentions, type MentionPart } from './mentionTokens';
import { ownerGroupTitle } from './memberGroups';
import { isStickerMessage } from './stickerMessages';

const BODY_LENGTH = 100;

function partText(part: MentionPart, channelId: string): string {
  switch (part.kind) {
    case 'text':
      return replaceEmojiShortcodesInMarkdownSource(part.text).replace(/[*_~`>#\-[\]]/g, '');
    case 'everyone':
      return part.token;
    case 'user': {
      const target = resolveChannelUser(channelId, part.userId);
      return `@${target ? spaceMemberName(target.member, target.user) : i18n.t('chat:message.mention.unknownUser')}`;
    }
    case 'role': {
      const spaces = useSpaceStore.getState();
      const space = selectChannelSpace(spaces, channelId);
      const name = part.roleId === OWNER_MENTION_ID
        ? (space && ownerGroupTitle(space)) || i18n.t('spaces:members.groups.owner')
        : spaces.roles.find((role) => role.id === part.roleId && role.spaceId === space?.id)?.name;
      return `@${name || i18n.t('chat:message.mention.unknownRole')}`;
    }
  }
}

/** The one line an OS notification shows of a message: what the app would show, without Markdown. */
export function notificationBody(message: MessageWithUser, channelId: string): string {
  if (message.type === 'system') {
    return dmSystemText(parseDmSystemEvent(message.content ?? ''), dmSystemActorName(message.user), 'preview');
  }
  if (isStickerMessage(message.content)) return i18n.t('chat:stickers.sticker');
  // A webhook's message may be cards alone.
  const text = message.content || webhookCardText(message.embeds);
  if (!text) return i18n.t('chat:notification.attachmentOnly');
  return splitMentions(text).map((part) => partText(part, channelId)).join('').slice(0, BODY_LENGTH);
}

/** The line a call leaves in its conversation while it rings: the ring has a notification of its own. */
export function isRingingCallLine(message: MessageWithUser): boolean {
  if (message.type !== 'system') return false;
  const event = parseDmSystemEvent(message.content ?? '');
  return event?.event === 'call_history' && event.status === 'ringing';
}
