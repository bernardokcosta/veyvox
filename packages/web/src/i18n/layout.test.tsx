import { createRef } from 'react';
import { render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from './index';
import { MentionTextarea } from '../components/chat/MentionTextarea';
import { composerMentions } from '../components/chat/composerMentions';

beforeEach(async () => {
  localStorage.clear();
  await setLanguage('en');
});

afterEach(async () => {
  vi.restoreAllMocks();
  await setLanguage('en');
});

describe('bidi isolation for user content', () => {
  it('marks the composer textarea and its mirror with automatic direction', () => {
    const textareaRef = createRef<HTMLTextAreaElement>();
    const mentionAnchorRef = createRef<HTMLSpanElement>();
    const model = composerMentions('hello', () => null);
    const { container } = render(
      <MentionTextarea model={model} textareaRef={textareaRef} mentionAnchorRef={mentionAnchorRef} onChange={vi.fn()} />,
    );
    expect(container.querySelector('textarea')).toHaveAttribute('dir', 'auto');
    expect(container.querySelector('[aria-hidden="true"] > div')).toHaveAttribute('dir', 'auto');
  });

  it('matches the mirror bidi treatment to the native textarea (per-paragraph)', () => {
    const textareaRef = createRef<HTMLTextAreaElement>();
    const mentionAnchorRef = createRef<HTMLSpanElement>();
    const model = composerMentions('hello', () => null);
    const { container } = render(
      <MentionTextarea model={model} textareaRef={textareaRef} mentionAnchorRef={mentionAnchorRef} onChange={vi.fn()} />,
    );
    // The native textarea resolves bidi per paragraph; the mirror must use the
    // same treatment or mixed LTR/RTL lines paint at different x offsets.
    expect(getComputedStyle(container.querySelector('[aria-hidden="true"] > div')!).unicodeBidi).toBe('plaintext');
  });
});
