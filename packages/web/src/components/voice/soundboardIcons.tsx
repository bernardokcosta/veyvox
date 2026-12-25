import type { ReactNode } from 'react';

function Glyph({ size = 18, children }: { size?: number; children: ReactNode }) {
  return <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className="shrink-0">{children}</svg>;
}

export const PlayIcon = ({ size }: { size?: number }) => <Glyph size={size}><path d="M8 5v14l11-7L8 5z" /></Glyph>;
export const StopIcon = ({ size }: { size?: number }) => <Glyph size={size}><path d="M6 6h12v12H6z" /></Glyph>;
export const HeadphonesIcon = ({ size }: { size?: number }) => (
  <Glyph size={size}><path d="M12 3a9 9 0 0 0-9 9v7a2 2 0 0 0 2 2h4v-8H5v-1a7 7 0 0 1 14 0v1h-4v8h4a2 2 0 0 0 2-2v-7a9 9 0 0 0-9-9z" /></Glyph>
);
export const StarIcon = ({ filled, size }: { filled: boolean; size?: number }) => (
  <Glyph size={size}>
    {filled
      ? <path d="M12 17.27 18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27z" />
      : <path d="m22 9.24-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4l-3.76 2.27 1-4.28-3.32-2.88 4.38-.38L12 6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z" />}
  </Glyph>
);
export const PencilIcon = ({ size }: { size?: number }) => (
  <Glyph size={size}><path d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z" /></Glyph>
);
export const TrashIcon = ({ size }: { size?: number }) => (
  <Glyph size={size}><path d="M6 19a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z" /></Glyph>
);
export const PlusIcon = ({ size }: { size?: number }) => <Glyph size={size}><path d="M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z" /></Glyph>;
export const MinusIcon = ({ size }: { size?: number }) => <Glyph size={size}><path d="M19 13H5v-2h14v2z" /></Glyph>;
export const SearchIcon = ({ size }: { size?: number }) => (
  <Glyph size={size}><path d="M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0a4.5 4.5 0 1 1 0-9 4.5 4.5 0 0 1 0 9z" /></Glyph>
);
export const ExpandIcon = ({ size }: { size?: number }) => (
  <Glyph size={size}><path d="M14 3v2h3.59l-5.3 5.29 1.42 1.42L19 6.41V10h2V3h-7zM5 14H3v7h7v-2H6.41l5.3-5.29-1.42-1.42L5 17.59V14z" /></Glyph>
);
export const UploadIcon = ({ size }: { size?: number }) => (
  <Glyph size={size}><path d="M11 16h2V7.83l3.59 3.58L18 10l-6-6-6 6 1.41 1.41L11 7.83V16zM4 18h16v2H4z" /></Glyph>
);

/** Shown on the clip that is playing. Still under `prefers-reduced-motion`. */
export function PlayingBars() {
  return (
    <span aria-hidden="true" className="flex items-end gap-0.5 h-3.5 shrink-0 text-accent-primary">
      {['0ms', '180ms', '90ms'].map(delay => (
        <span key={delay} className="soundboard-bar w-[3px] h-full rounded-full bg-current" style={{ animationDelay: delay }} />
      ))}
    </span>
  );
}
