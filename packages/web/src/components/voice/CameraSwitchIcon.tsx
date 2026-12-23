/** A camera with an arrow around its lens: go to the other camera. */
export function CameraSwitchIcon({ className = 'w-5 h-5' }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 8.25A2.25 2.25 0 015.25 6h1.9l1.3-1.9A1.5 1.5 0 019.7 3.5h4.6a1.5 1.5 0 011.25.6L16.85 6h1.9A2.25 2.25 0 0121 8.25v9a2.25 2.25 0 01-2.25 2.25H5.25A2.25 2.25 0 013 17.25z" />
      <path d="M8.6 13.6a3.5 3.5 0 016.2-3.1M15.4 11.9a3.5 3.5 0 01-6.2 3.1" />
      <path d="M15 8.4v2.2h-2.2M9 17.1v-2.2h2.2" />
    </svg>
  );
}
