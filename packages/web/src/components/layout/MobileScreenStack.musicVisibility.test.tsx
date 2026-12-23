import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useUIStore } from '../../stores/uiStore';
import { MobileScreenStack } from './MobileScreenStack';
import { useMobileScreenVisible } from './MobileScreenVisibility';
function Probe({ name }: { name: string }) { return <output data-testid={name}>{String(useMobileScreenVisible())}</output>; }
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); });
describe('actual settled mobile screen visibility', () => {
  it('keeps retained and animating screens inactive until the real top view settles', () => {
    vi.useFakeTimers(); useUIStore.setState({ mobileStack: [{ screen: 'voice-full' }] });
    render(<MobileScreenStack rootScreen={<Probe name="root" />} screenMap={{ 'voice-full': () => <Probe name="voice" />, chat: () => <Probe name="chat" /> }} />);
    expect(screen.getByTestId('voice')).toHaveTextContent('true'); expect(screen.getByTestId('root')).toHaveTextContent('false');
    act(() => useUIStore.getState().pushMobileScreen('chat'));
    expect(screen.getByTestId('voice')).toHaveTextContent('false'); expect(screen.getByTestId('chat')).toHaveTextContent('false');
    act(() => vi.advanceTimersByTime(40)); expect(screen.getByTestId('chat')).toHaveTextContent('true');
    act(() => useUIStore.getState().popMobileScreen());
    expect(screen.getByTestId('voice')).toHaveTextContent('false'); expect(screen.getByTestId('chat')).toHaveTextContent('false');
    act(() => vi.advanceTimersByTime(199)); expect(screen.getByTestId('voice')).toHaveTextContent('false');
    act(() => vi.advanceTimersByTime(1)); expect(screen.getByTestId('voice')).toHaveTextContent('true');
  });
  it('changes screens at once with reduced motion', () => {
    const matchMedia = window.matchMedia;
    vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ ...matchMedia(query), matches: query.includes('reduced-motion') }));
    useUIStore.setState({ mobileStack: [] });
    render(<MobileScreenStack rootScreen={<Probe name="root" />} screenMap={{ chat: () => <Probe name="chat" /> }} />);
    act(() => useUIStore.getState().pushMobileScreen('chat'));
    expect(screen.getByTestId('chat')).toHaveTextContent('true');
    act(() => useUIStore.getState().popMobileScreen());
    expect(screen.queryByTestId('chat')).toBeNull(); expect(screen.getByTestId('root')).toHaveTextContent('true');
  });
});
