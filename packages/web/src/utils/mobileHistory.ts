import { useUIStore } from '../stores/uiStore';

/**
 * What the phone's back button (and the browser's) does in the mobile shell.
 *
 * Every pushed screen and every open layer (a dialog, a sheet, a menu) owns one
 * history entry, so one back press closes one thing: the top layer first, then
 * the top screen. What the interface closes by itself gives its entry back. An
 * entry whose owner is already gone is passed over, never left as a press that
 * does nothing.
 */

interface EntryState {
  /** Set on the entry of a screen: how many screens are open at it. */
  mobileDepth?: number;
  /** Set on the entry of a layer. */
  backLayer?: string;
}

interface BackLayer {
  id: string;
  close: () => void;
  /** Its history entry exists. */
  entered: boolean;
}

// A layer still open this long after a back press refused to close, or closes
// with an animation. It gets an entry again.
const CLOSE_GRACE_MS = 400;
// A traversal takes milliseconds. Should its popstate never come, back works again after this.
const TRAVERSAL_LIMIT_MS = 1_000;
// Entries outlive a reload and layers do not, so ids must not repeat across one.
const SESSION = Math.random().toString(36).slice(2);

const layers: BackLayer[] = [];
let nextLayer = 0;
let watching = false;
/**
 * A `history.back()` of this module is under way: to pass over an entry (its
 * popstate closes nothing), or for a press on a back button in the interface.
 */
let traversal: 'retreat' | 'press' | null = null;
let traversalTimer: ReturnType<typeof setTimeout> | undefined;

const entry = (): EntryState => (history.state ?? {}) as EntryState;
const openScreens = () => useUIStore.getState().mobileStack.length;

function endTraversal(): void {
  traversal = null;
  clearTimeout(traversalTimer);
}

function traverse(kind: 'retreat' | 'press'): void {
  traversal = kind;
  traversalTimer = setTimeout(endTraversal, TRAVERSAL_LIMIT_MS);
  history.back();
}

function isAbandoned({ backLayer, mobileDepth }: EntryState): boolean {
  if (backLayer !== undefined) return !layers.some((layer) => layer.id === backLayer);
  return mobileDepth !== undefined && mobileDepth > openScreens();
}

/** Leave the current entry when nothing on screen belongs to it any more. */
function leaveAbandonedEntry(): void {
  if (watching && !traversal && isAbandoned(entry())) traverse('retreat');
}

function enterLayers(): void {
  if (!watching || traversal) return;
  for (const layer of layers) {
    if (layer.entered) continue;
    layer.entered = true;
    const current = entry();
    // One dialog replacing another keeps the entry.
    if (current.backLayer !== undefined && isAbandoned(current)) history.replaceState({ backLayer: layer.id }, '');
    else history.pushState({ backLayer: layer.id }, '');
  }
}

function popScreen(): void {
  const ui = useUIStore.getState();
  const top = ui.mobileStack.at(-1);
  ui.popMobileScreen();
  // The profile screen is a dialog over an empty screen: they go together.
  if (top?.screen === 'user-profile' && ui.activeModal === 'userProfile') ui.closeModal();
}

function onPopState(): void {
  let closing = false;
  const passedOver = traversal === 'retreat';
  endTraversal();
  if (!passedOver) {
    const layer = layers.at(-1);
    if (layer) {
      closing = true;
      layer.entered = false;
      layer.close();
      setTimeout(enterLayers, CLOSE_GRACE_MS);
    } else {
      popScreen();
    }
  }
  leaveAbandonedEntry();
  // Those opened while an entry was being passed over waited for it.
  if (!closing) enterLayers();
}

/** Handle back presses while the mobile shell is mounted. Returns the cleanup. */
export function watchMobileBack(): () => void {
  watching = true;
  window.addEventListener('popstate', onPopState);
  enterLayers();
  return () => {
    watching = false;
    endTraversal();
    window.removeEventListener('popstate', onPopState);
  };
}

/** Put a layer over what is open. Returns the function that says it closed. */
export function openBackLayer(close: () => void): () => void {
  const layer: BackLayer = { id: `${SESSION}:${++nextLayer}`, close, entered: false };
  layers.push(layer);
  enterLayers();
  return () => {
    layers.splice(layers.indexOf(layer), 1);
    // On the next task: a navigation in the same click puts its entry on top,
    // and going back now would undo it.
    if (layer.entered) setTimeout(leaveAbandonedEntry, 0);
  };
}

/** Close the top screen from the interface: a back button in a header. */
export function goBackMobile(): void {
  if (traversal === 'press') return;
  const ownsEntry = openScreens() > 0 && entry().mobileDepth === openScreens();
  if (watching && !traversal && ownsEntry) traverse('press');
  else popScreen();
}

/** The edge swipe: like the back button of the phone, it closes a layer first. */
export function swipeBackMobile(): void {
  const layer = layers.at(-1);
  if (layer) layer.close();
  else goBackMobile();
}

/** The current entry was made by a screen or a layer, not by a navigation. */
export function isMobileEntry(): boolean {
  const { backLayer, mobileDepth } = entry();
  return backLayer !== undefined || mobileDepth !== undefined;
}

/**
 * Open a screen on the entry a navigation just made, instead of a second one
 * for the same step.
 */
export function openScreenOnCurrentEntry(screen: string, params: Record<string, string>): void {
  useUIStore.setState((state) => ({ mobileStack: [...state.mobileStack, { screen, params }] }));
  const kept: Record<string, unknown> = { ...(history.state as Record<string, unknown> | null) };
  delete kept.backLayer;
  history.replaceState({ ...kept, mobileScreen: screen, mobileDepth: openScreens() }, '');
}
