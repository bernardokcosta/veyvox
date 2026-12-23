import { describe, expect, it } from 'vitest';
import { MAX_MESSAGE_LENGTH } from '@veyvox/shared';
import { parseSlackPayload, parseWebhookPayload, type WebhookPost } from './webhookPayload.js';

const defaults = { name: 'Deploys', avatar: 'hook.png' };

function discord(body: unknown): WebhookPost {
  const result = parseWebhookPayload(body, defaults);
  if (!result.ok) throw new Error(result.code);
  return result.post;
}

function slack(body: unknown): WebhookPost {
  const result = parseSlackPayload(body, defaults);
  if (!result.ok) throw new Error(result.code);
  return result.post;
}

const refusal = (body: unknown) => {
  const result = parseWebhookPayload(body, defaults);
  return result.ok ? null : result.code;
};

describe('parseWebhookPayload', () => {
  it('uses the name and avatar of the webhook unless the sender gives its own', () => {
    expect(discord({ content: ' hi ' })).toMatchObject({ content: 'hi', name: 'Deploys', avatar: 'hook.png', cards: [] });
    expect(discord({ content: 'hi', username: '', avatar_url: null })).toMatchObject({ name: 'Deploys', avatar: 'hook.png' });
    expect(discord({ content: 'hi', username: 'CI', avatar_url: 'https://example.com/a.png' }))
      .toMatchObject({ name: 'CI', avatar: 'https://example.com/a.png' });
  });

  it('refuses names that are not one visible line, and URLs that are not plain http(s)', () => {
    for (const username of ['a\nb', '\u202Eabc', 'x'.repeat(81), 5]) expect(refusal({ content: 'x', username })).toBe('invalid_body');
    for (const url of ['javascript:alert(1)', 'data:image/png;base64,AA', '/api/uploads/other.png', 'https://user:pw@example.com/a.png']) {
      expect(refusal({ content: 'x', avatar_url: url })).toBe('invalid_body');
      expect(refusal({ embeds: [{ title: 't', url }] })).toBe('invalid_body');
      expect(refusal({ embeds: [{ image: { url } }] })).toBe('invalid_body');
    }
  });

  it('copies only the known parts of an embed', () => {
    const { cards } = discord({ embeds: [{
      type: 'rich', title: 'Build', description: '', url: 'https://example.com', color: 255, html: '<b>', provider: { name: 'x' },
      author: { name: 'ci', icon_url: 'https://example.com/i.png' }, footer: { text: 'end' },
      fields: [{ name: 'Branch', value: 'main', inline: true }],
    }] });
    expect(cards).toEqual([{
      embedType: 'webhook', provider: null, embedUrl: null, width: null, height: null, image: null, description: null,
      title: 'Build', url: 'https://example.com/', color: '#0000ff', author: 'ci', footer: 'end',
      fields: [{ name: 'Branch', value: 'main', inline: true }],
    }]);
  });

  it('holds the size limits', () => {
    expect(refusal({ content: 'x'.repeat(MAX_MESSAGE_LENGTH + 1) })).toBe('content_too_long');
    expect(refusal({ embeds: Array.from({ length: 11 }, () => ({ title: 't' })) })).toBe('invalid_body');
    expect(refusal({ embeds: [{ description: 'x'.repeat(4000) }, { description: 'x'.repeat(2001) }] })).toBe('invalid_body');
    expect(refusal({ embeds: [{ title: 't', fields: Array.from({ length: 26 }, () => ({ name: 'a', value: 'b' })) }] })).toBe('invalid_body');
  });

  it('refuses a message that shows nothing', () => {
    expect(refusal({})).toBe('message_empty');
    expect(refusal({ content: '  ', embeds: [] })).toBe('message_empty');
    expect(refusal({ embeds: [{}] })).toBe('invalid_body');
    for (const body of [null, [], 'text', undefined]) expect(refusal(body)).toBe('invalid_body');
  });

  it('applies allowed_mentions', () => {
    const content = '<@1> <@2> <@&9> `<@1>`';
    expect(discord({ content })).toMatchObject({ content, mentionRoleIds: ['9'] });
    expect(discord({ content, allowed_mentions: { parse: [] } }))
      .toMatchObject({ content: '<@\u200b1> <@\u200b2> <@&9> `<@1>`', mentionRoleIds: [] });
    expect(discord({ content, allowed_mentions: { users: ['1'], roles: ['9'] } }))
      .toMatchObject({ content: '<@1> <@\u200b2> <@&9> `<@1>`', mentionRoleIds: ['9'] });
    expect(refusal({ content, allowed_mentions: { parse: ['all'] } })).toBe('invalid_body');
  });
});

describe('parseSlackPayload', () => {
  it('turns Slack markup into markdown outside code', () => {
    expect(slack({ text: '*bold* ~gone~ <https://a.test/x|the build> `*code*` a &amp; b' }).content)
      .toBe('**bold** ~~gone~~ [the build](<https://a.test/x>) `*code*` a & b');
  });

  it('shows broadcasts as text and does not let an escaped token become a mention', () => {
    expect(slack({ text: '<!here> <!channel|channel> &lt;@123&gt;' }).content).toBe('@here @channel <@\u200b123>');
  });

  it('prefers blocks to their fallback text', () => {
    expect(slack({ text: 'fallback', blocks: [
      { type: 'header', text: { type: 'plain_text', text: 'Title' } },
      { type: 'divider' },
      { type: 'section', fields: [{ type: 'mrkdwn', text: '*A*' }] },
    ] }).content).toBe('Title\n**A**');
  });

  it('turns attachments into cards, numbers and gaps included', () => {
    const { cards } = slack({ attachments: [
      { fallback: 'f', color: 'danger', title: 'Alert', title_link: 'https://a.test/', fields: [{ title: 'Count', value: 3, short: true }, { title: '', value: 'x' }] },
      { color: 'good' },
      { fallback: 'only this' },
    ] });
    expect(cards).toHaveLength(2);
    expect(cards[0]).toMatchObject({ title: 'Alert', color: '#a30200', description: null, fields: [
      { name: 'Count', value: '3', inline: true }, { name: '\u2013', value: 'x', inline: false },
    ] });
    expect(cards[1]).toMatchObject({ description: 'only this' });
  });

  it('refuses what is not a Slack body', () => {
    for (const body of [null, { text: 5 }, { text: 'x', attachments: 'y' }]) expect(parseSlackPayload(body, defaults)).toEqual({ ok: false, code: 'invalid_body' });
  });
});
