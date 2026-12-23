import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, expect, it } from 'vitest';
import { useThemeStore } from '../../../stores/themeStore';
import { ThemeSection } from './ThemeSection';

beforeEach(() => {
  localStorage.clear();
  useThemeStore.setState({ preference: 'auto', system: 'dark' });
});

it('offers automatic, light and dark, with automatic as the default', () => {
  render(<ThemeSection />);
  expect(screen.getAllByRole('radio').map((radio) => (radio as HTMLInputElement).value)).toEqual(['auto', 'light', 'dark']);
  expect(screen.getByRole('radio', { checked: true })).toHaveProperty('value', 'auto');
});

it('saves the choice', () => {
  render(<ThemeSection />);
  const light = screen.getAllByRole('radio').find((radio) => (radio as HTMLInputElement).value === 'light');
  if (!light) throw new Error('no light option');
  fireEvent.click(light);
  expect(useThemeStore.getState().preference).toBe('light');
  expect(JSON.parse(localStorage.getItem('backspace-theme') ?? '{}')).toMatchObject({ state: { preference: 'light' } });
});
