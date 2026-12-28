/** Soundboard clips are canonical PCM WAV: mono, 48 kHz, signed 16-bit. */
export const SOUNDBOARD_SAMPLE_RATE = 48_000;
export const MAX_SOUNDBOARD_BYTES = 20 * 1024 * 1024;
export const MAX_SOUNDBOARD_SOUNDS = 100;
export const MAX_SOUNDBOARD_NAME = 48;
/** Product ceiling: no space may allow clips longer than 30 seconds. */
export const MAX_SOUNDBOARD_SECONDS = 30;

export interface SoundboardSettings {
  enabled: boolean;
  allowMemberUploads: boolean;
  maxDurationSeconds: number;
  maxSounds: number;
}

export const DEFAULT_SOUNDBOARD_SETTINGS: SoundboardSettings = {
  enabled: true, allowMemberUploads: true, maxDurationSeconds: MAX_SOUNDBOARD_SECONDS, maxSounds: MAX_SOUNDBOARD_SOUNDS,
};

export interface SoundboardSound {
  id: string;
  spaceId: string;
  uploaderId: string;
  name: string;
  emoji: string;
  filename: string;
  durationSeconds: number;
  createdAt: number;
}

export interface SoundboardDocument {
  settings: SoundboardSettings;
  sounds: SoundboardSound[];
}
