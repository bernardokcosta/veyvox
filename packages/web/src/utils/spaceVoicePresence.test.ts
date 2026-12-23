import { describe, it, expect } from 'vitest';
import { spaceHasVoiceUsers, spaceVoiceUserIds, splitVoicePreview, SPACE_VOICE_PREVIEW_LIMIT } from './spaceVoicePresence';

// Channels: two voice channels of space s1 and one of s2. A DM call room is not indexed.
const channelToSpaceMap = new Map([
  ['v1', 's1'],
  ['v2', 's1'],
  ['v3', 's2'],
]);

describe('spaceVoiceUserIds', () => {
  it('lists the occupants of the space channels in channel then join order, each once', () => {
    const voiceUsers = new Map([
      ['v1', ['a', 'b']],
      ['v3', ['x']],
      ['v2', ['c', 'a']],
    ]);
    expect(spaceVoiceUserIds('s1', voiceUsers, channelToSpaceMap)).toEqual(['a', 'b', 'c']);
  });

  it('keeps DM rooms out', () => {
    const voiceUsers = new Map([
      ['dm1', ['caller']],
      ['v1', ['a']],
    ]);
    expect(spaceVoiceUserIds('s1', voiceUsers, channelToSpaceMap)).toEqual(['a']);
  });

  it('is empty when nobody is in voice in the space', () => {
    const voiceUsers = new Map([['v3', ['x']], ['v1', []]]);
    expect(spaceVoiceUserIds('s1', voiceUsers, channelToSpaceMap)).toEqual([]);
  });
});

describe('spaceHasVoiceUsers', () => {
  it('is true only when a channel of the space has an occupant', () => {
    const voiceUsers = new Map([['v1', []], ['v3', ['x']]]);
    expect(spaceHasVoiceUsers('s1', voiceUsers, channelToSpaceMap)).toBe(false);
    expect(spaceHasVoiceUsers('s2', voiceUsers, channelToSpaceMap)).toBe(true);
  });
});

describe('splitVoicePreview', () => {
  it('shows everyone when they fit', () => {
    expect(splitVoicePreview(['a', 'b', 'c', 'd', 'e'])).toEqual({ shown: ['a', 'b', 'c', 'd', 'e'], overflow: 0 });
  });

  it('shows the first five and counts the rest', () => {
    const ids = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];
    expect(SPACE_VOICE_PREVIEW_LIMIT).toBe(5);
    expect(splitVoicePreview(ids)).toEqual({ shown: ['a', 'b', 'c', 'd', 'e'], overflow: 3 });
  });

  it('handles an empty list', () => {
    expect(splitVoicePreview([])).toEqual({ shown: [], overflow: 0 });
  });
});
