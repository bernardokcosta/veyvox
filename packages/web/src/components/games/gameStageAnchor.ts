import { create } from 'zustand';

export interface GameStageRect {
  top: number;
  left: number;
  width: number;
  height: number;
}

interface GameStageAnchorState {
  mounted: boolean;
  rect: GameStageRect | null;
  setStageSlot: (mounted: boolean, rect: GameStageRect | null) => void;
}

/**
 * Shared layout anchor between `GameStage` (inside `VoiceGrid`) and `GameSession`
 * (which owns the single persistent `<GameIframeHost>`). Keeping the iframe under
 * one unchanging React parent prevents browser iframe reloads on minimize/refocus.
 */
export const useGameStageAnchor = create<GameStageAnchorState>((set) => ({
  mounted: false,
  rect: null,
  setStageSlot: (mounted, rect) => set({ mounted, rect }),
}));
