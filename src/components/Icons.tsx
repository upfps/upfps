import type { SVGProps } from "react";

type P = SVGProps<SVGSVGElement> & { size?: number };

function Stroke({ size = 18, children, ...rest }: P) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      aria-hidden="true"
      {...rest}
    >
      {children}
    </svg>
  );
}

export function Bolt({ size = 14, color = "#0E1013" }: { size?: number; color?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill={color} aria-hidden="true">
      <path d="M13 2 4 14h7l-1 8 9-12h-7z" />
    </svg>
  );
}

export const IconHome = (p: P) => (
  <Stroke {...p}>
    <path d="M3 11 12 4l9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z" />
  </Stroke>
);

/** Игровой режим в меню — контурная молния, как у остальных пунктов. */
export const IconBolt = (p: P) => (
  <Stroke {...p} strokeLinejoin="round">
    <path d="M13 2 4 14h7l-1 8 9-12h-7z" />
  </Stroke>
);

export const IconProcesses = (p: P) => (
  <Stroke {...p}>
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M7 9h10M7 13h6" />
  </Stroke>
);

export const IconChip = (p: P) => (
  <Stroke {...p}>
    <rect x="5" y="5" width="14" height="14" rx="2" />
    <path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3" />
  </Stroke>
);

export const IconSliders = (p: P) => (
  <Stroke {...p}>
    <path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12" />
    <circle cx="16" cy="6" r="2" />
    <circle cx="10" cy="12" r="2" />
    <circle cx="18" cy="18" r="2" />
  </Stroke>
);

export const IconGamepad = (p: P) => (
  <Stroke {...p}>
    <path d="M7 8h10a5 5 0 0 1 4.8 6.4l-.6 2.1a2.5 2.5 0 0 1-4.3.9L15 15H9l-1.9 2.4a2.5 2.5 0 0 1-4.3-.9l-.6-2.1A5 5 0 0 1 7 8z" />
    <path d="M8 10.5v3M6.5 12h3M15.5 11.5h.01M17.5 12.5h.01" />
  </Stroke>
);

export const IconMouse = (p: P) => (
  <Stroke {...p}>
    <rect x="7" y="2" width="10" height="20" rx="5" />
    <path d="M12 6v4" />
  </Stroke>
);

export const IconHeadset = (p: P) => (
  <Stroke {...p}>
    <path d="M4 15v-3a8 8 0 0 1 16 0v3" />
    <rect x="3" y="14" width="4" height="6" rx="1.5" />
    <rect x="17" y="14" width="4" height="6" rx="1.5" />
  </Stroke>
);

export const IconPulse = (p: P) => (
  <Stroke {...p}>
    <path d="M3 12h4l3-8 4 16 3-8h4" />
  </Stroke>
);

export const IconGauge = (p: P) => (
  <Stroke {...p}>
    <path d="M4 17a8 8 0 1 1 16 0" />
    <path d="m12 17 4-5" />
  </Stroke>
);

export const IconShield = (p: P) => (
  <Stroke {...p}>
    <path d="M12 3 4 6v6c0 4.5 3.4 8.3 8 9 4.6-.7 8-4.5 8-9V6z" />
  </Stroke>
);

export const IconRefresh = (p: P) => (
  <Stroke size={16} {...p}>
    <path d="M21 12a9 9 0 1 1-3-6.7L21 8M21 3v5h-5" />
  </Stroke>
);

export const IconMinimize = (p: P) => (
  <Stroke size={14} {...p}>
    <path d="M5 12h14" />
  </Stroke>
);

export const IconClose = (p: P) => (
  <Stroke size={14} {...p}>
    <path d="M6 6l12 12M18 6 6 18" />
  </Stroke>
);

export const IconSend = (p: P) => (
  <Stroke size={18} {...p}>
    <path d="m22 2-7 20-4-9-9-4z" />
    <path d="M22 2 11 13" />
  </Stroke>
);
