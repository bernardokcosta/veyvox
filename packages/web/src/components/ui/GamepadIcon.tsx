/** The controller that stands for the call's games. */
export function GamepadIcon({ size, className }: { size: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" className={className} aria-hidden="true">
      <path d="M7 5h10c2 0 3.5 1.5 4 4l1 7c.4 3-2.5 4.2-4.3 2.4L15 16H9l-2.7 2.4C4.5 20.2 1.6 19 2 16l1-7c.5-2.5 2-4 4-4ZM7 8v3H4v2h3v3h2v-3h3v-2H9V8H7Zm9 1a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm3 4a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z" />
    </svg>
  );
}
