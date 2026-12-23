import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useDeviceNotificationStore } from '../../../stores/deviceNotificationStore';
import { NotificationsPanel } from './NotificationsPanel';

const requestPermission = vi.fn();
const browser = { permission: 'default' as NotificationPermission, requestPermission };

beforeEach(() => {
  localStorage.clear();
  requestPermission.mockReset().mockImplementation(async () => { browser.permission = 'granted'; return 'granted'; });
  browser.permission = 'default';
  vi.stubGlobal('Notification', browser);
  vi.stubGlobal('isSecureContext', true);
  useDeviceNotificationStore.setState({ chosen: false, permission: 'default' });
});
afterEach(() => vi.unstubAllGlobals());

const toggle = () => screen.getByRole('switch', { name: 'Notifications on this device' });

describe('NotificationsPanel', () => {
  it('starts off, and asks for the permission only on the switch', async () => {
    render(<NotificationsPanel />);
    expect(toggle()).toHaveAttribute('aria-checked', 'false');
    expect(requestPermission).not.toHaveBeenCalled();
    await act(async () => { fireEvent.click(toggle()); });
    expect(requestPermission).toHaveBeenCalledOnce();
    expect(toggle()).toHaveAttribute('aria-checked', 'true');
    expect(localStorage.getItem('veyvox_notifications')).toBe('1');
  });

  it('stays off when the permission is refused, and says what to do', async () => {
    requestPermission.mockImplementation(async () => { browser.permission = 'denied'; return 'denied'; });
    render(<NotificationsPanel />);
    await act(async () => { fireEvent.click(toggle()); });
    expect(toggle()).toHaveAttribute('aria-checked', 'false');
    expect(toggle()).toBeDisabled();
    expect(screen.getByRole('status')).toHaveTextContent('Blocked in your browser');
  });

  it('says why there are none', () => {
    vi.stubGlobal('isSecureContext', false);
    useDeviceNotificationStore.setState({ permission: 'unsupported' });
    render(<NotificationsPanel />);
    expect(toggle()).toBeDisabled();
    expect(screen.getByRole('status')).toHaveTextContent('https');
  });
});
