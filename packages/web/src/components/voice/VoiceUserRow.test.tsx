import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import { VoiceUserRow } from './VoiceUserRow';

const baseProps = {
  userId: 'user-1',
  displayName: 'Ada',
  avatar: null,
};

describe('VoiceUserRow', () => {
  it('shows an unobtrusive connection warning beside the participant', () => {
    render(
      <VoiceUserRow
        {...baseProps}
        connectionWarning="Ada has an unstable connection"
      />,
    );

    const warning = screen.getByLabelText('Ada has an unstable connection');
    expect(warning).toHaveAttribute('title', 'Ada has an unstable connection');
    expect(warning).toHaveClass('text-status-idle');
  });

  it('does not reserve status space when the connection is healthy', () => {
    const { container } = render(<VoiceUserRow {...baseProps} />);

    expect(container.querySelector('[aria-label*="connection"]')).toBeNull();
  });

  it('shows who is in a game beside LIVE and the mute icons', () => {
    render(<VoiceUserRow {...baseProps} gameName="Juno" isScreenSharing isMuted isDeafened />);

    expect(screen.getByRole('img', { name: 'Playing Juno' })).toHaveAttribute('title', 'Playing Juno');
    expect(screen.getByText('LIVE')).toBeInTheDocument();
  });

  it('shows no controller for someone in no game', () => {
    render(<VoiceUserRow {...baseProps} isScreenSharing />);

    expect(screen.queryByRole('img', { name: /Playing/ })).toBeNull();
  });
});
