import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { useUIStore } from '../../stores/uiStore';
import { useContextMenuStore, type ContextMenuItem } from '../../stores/contextMenuStore';
import { isElectron } from '../../platform/platform';
import { ContextMenuRenderer } from '../ui/ContextMenuRenderer';
import { ImagePreview } from './ImagePreview';

vi.mock('../../platform/platform', () => ({
  isElectron: vi.fn(),
}));

vi.mock('../../utils/imageActions', () => ({
  saveImage: vi.fn(),
  copyImageToClipboard: vi.fn(),
}));

function menuLabels(): string[] {
  return (useContextMenuStore.getState().menu?.items ?? [])
    .flatMap((item) => ('label' in item ? [item.label] : []));
}

function renderPreview() {
  return render(
    <>
      <ImagePreview />
      <ContextMenuRenderer />
    </>,
  );
}

describe('ImagePreview', () => {
  beforeEach(() => {
    vi.mocked(isElectron).mockReturnValue(false);
    useUIStore.getState().openImagePreview('/test-image.png');
  });

  afterEach(() => {
    act(() => useContextMenuStore.getState().close());
    useUIStore.getState().closeImagePreview();
  });

  it('covers the complete browser viewport', () => {
    render(<ImagePreview />);

    expect(overlay()).toHaveClass('top-0');
    expect(overlay()).not.toHaveClass('top-[var(--titlebar-inset)]');
  });

  it('stays below the native window controls in Electron', () => {
    vi.mocked(isElectron).mockReturnValue(true);

    render(<ImagePreview />);

    expect(overlay()).toHaveClass('top-[var(--titlebar-inset)]');
    expect(overlay()).not.toHaveClass('top-0');
  });

  it('renders at the document body, not inside the element that mounts it', () => {
    const { container } = render(<ImagePreview />);

    expect(container).not.toContainElement(overlay());
    expect(overlay().parentElement).toBe(document.body);
  });

  it('renders into the fullscreen element while one is active', () => {
    // Images open from the call chat panel, which also shows in the
    // fullscreen voice call, where only the fullscreen element renders.
    const stage = document.createElement('div');
    document.body.appendChild(stage);
    Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => stage });
    try {
      render(<ImagePreview />);
      expect(overlay().parentElement).toBe(stage);
    } finally {
      Reflect.deleteProperty(document, 'fullscreenElement');
      stage.remove();
    }
  });

  it('closes on Escape', () => {
    render(<ImagePreview />);

    fireEvent.keyDown(document, { key: 'Escape' });

    expect(useUIStore.getState().activeModal).toBeNull();
    expect(useUIStore.getState().imagePreviewUrl).toBeNull();
    expect(screen.queryByRole('img')).toBeNull();
  });

  it('ignores other keys', () => {
    render(<ImagePreview />);

    fireEvent.keyDown(document, { key: 'Enter' });

    expect(useUIStore.getState().activeModal).toBe('imagePreview');
  });

  it('leaves an Escape already handled by a layer above it (a context menu)', () => {
    render(<ImagePreview />);
    const menuHandler = (e: KeyboardEvent) => e.preventDefault();
    document.body.addEventListener('keydown', menuHandler);

    fireEvent.keyDown(document.body, { key: 'Escape' });
    document.body.removeEventListener('keydown', menuHandler);

    expect(useUIStore.getState().activeModal).toBe('imagePreview');
  });

  it('stops listening once closed', () => {
    render(<ImagePreview />);
    fireEvent.keyDown(document, { key: 'Escape' });
    useUIStore.setState({ activeModal: 'createSpace' });

    fireEvent.keyDown(document, { key: 'Escape' });

    expect(useUIStore.getState().activeModal).toBe('createSpace');
  });

  describe('its menu', () => {
    it('offers the image actions on a right click when the image belongs to nothing else', () => {
      renderPreview();
      fireEvent.contextMenu(screen.getByAltText('Image preview'));

      expect(menuLabels()).toEqual(['Save Image', 'Copy Image', 'Open Original']);
    });

    it('offers the menu its opener builds, built when it opens', () => {
      const items: ContextMenuItem[] = [{ key: 'reply', type: 'action', label: 'Reply', onClick: vi.fn() }];
      const buildItems = vi.fn(() => items);
      useUIStore.getState().openImagePreview('/test-image.png', { owner: {}, buildItems });
      renderPreview();
      expect(buildItems).not.toHaveBeenCalled();

      fireEvent.contextMenu(screen.getByAltText('Image preview'));

      expect(buildItems).toHaveBeenCalledOnce();
      expect(menuLabels()).toEqual(['Reply']);
    });

    it('opens from the More actions button too, and a second press closes it', () => {
      renderPreview();
      const more = screen.getByRole('button', { name: 'More actions' });

      fireEvent.mouseDown(more);
      fireEvent.click(more);
      expect(menuLabels()).toEqual(['Save Image', 'Copy Image', 'Open Original']);

      fireEvent.mouseDown(more);
      fireEvent.click(more);
      expect(useContextMenuStore.getState().menu).toBeNull();
      expect(useUIStore.getState().activeModal).toBe('imagePreview');
    });

    it('closes on a press beside it without closing the preview; the next press closes the preview', () => {
      renderPreview();
      const backdrop = overlay();
      fireEvent.contextMenu(screen.getByAltText('Image preview'));

      fireEvent.mouseDown(backdrop);
      fireEvent.click(backdrop);
      expect(useContextMenuStore.getState().menu).toBeNull();
      expect(useUIStore.getState().activeModal).toBe('imagePreview');

      fireEvent.mouseDown(backdrop);
      fireEvent.click(backdrop);
      expect(useUIStore.getState().activeModal).toBeNull();
    });
  });
});

describe('closeImagePreviewOf', () => {
  afterEach(() => {
    useUIStore.getState().closeImagePreview();
    useUIStore.getState().closeModal();
  });

  it('closes the preview its owner opened, and only that one', () => {
    const owner = {};
    useUIStore.getState().openImagePreview('/a.png', { owner, buildItems: () => [] });

    useUIStore.getState().closeImagePreviewOf({});
    expect(useUIStore.getState().activeModal).toBe('imagePreview');

    useUIStore.getState().closeImagePreviewOf(owner);
    expect(useUIStore.getState()).toMatchObject({ activeModal: null, imagePreviewUrl: null, imagePreviewMenuSource: null });
  });

  it('leaves alone a dialog that has replaced the preview', () => {
    const owner = {};
    useUIStore.getState().openImagePreview('/a.png', { owner, buildItems: () => [] });
    useUIStore.getState().openModal('userSettings');

    useUIStore.getState().closeImagePreviewOf(owner);
    expect(useUIStore.getState()).toMatchObject({ activeModal: 'userSettings', imagePreviewMenuSource: null });
  });
});

/** The preview's full-window overlay, wherever it was portaled. */
function overlay(): HTMLElement {
  const overlayEl = screen.getByRole('img').closest('.fixed');
  if (!(overlayEl instanceof HTMLElement)) throw new Error('preview overlay not rendered');
  return overlayEl;
}
